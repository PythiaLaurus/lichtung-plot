//! Cumulative signed-delta and multi-series staged waterfall plots.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]

use std::collections::{HashMap, HashSet};

use num_bigint::{BigInt, BigUint};

use crate::alpha::{
    marks::{fill_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::data::RawKey;
use crate::decorations::legend::source::{FillRole, GuideSourceKey};
use crate::input::{WaterfallBase, WaterfallInput};
use crate::layout::{PhysicalTextAlignment, PixelRect, ResolvedTextPlan};
use crate::numeric::binary::{signed_ratio, units};
use crate::orchestrator::registration::CategoricalBinding;
use crate::render::backend::{
    with_clip, Backend, FillStyle, LineStyle, PlacedText, PlannedTextPlacement, Point2D, TextAnchor,
};
use crate::spec::{PlotMeasureContext, PlotRenderResult, WaterfallMeasure};
use crate::Error;

mod result;
mod totals;

#[derive(Debug)]
pub(crate) struct PreparedWaterfall {
    pub(crate) range: (f64, f64),
    pub(crate) stage_count: usize,
    pub(crate) is_stages: bool,
    pub(crate) series: Vec<String>,
    pub(crate) series_keys: Vec<RawKey>,
    observed_series: Vec<bool>,
    pub(crate) series_value_slots: Vec<Vec<usize>>,
    pub(crate) series_segment_starts: Vec<Vec<usize>>,
    spans: Vec<WaterfallSpan>,
    show_connectors: bool,
    show_direction_cues: bool,
    total_candidates: Vec<(f64, crate::Text)>,
    total_variants: Vec<(Vec<bool>, totals::TotalVariant)>,
}

pub(crate) struct WaterfallTotalsPrepare<'v> {
    pub(crate) numeric: crate::numeric::source::NumericBinding<'v>,
    pub(crate) axes: [crate::orchestrator::registration::BaseAxisRef<'v>; 2],
    pub(crate) format: Option<&'v std::sync::Arc<crate::numeric::format::NumericFormat>>,
}

impl PreparedWaterfall {
    pub(crate) fn positioned_groups(&self) -> Option<&[String]> {
        (!self.series.is_empty()).then_some(&self.series)
    }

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
    ) -> crate::Result<Vec<GuideSourceKey>> {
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
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let fill = theme.marks.get_fills().get_bodies().get_waterfall_bar();
        for span in &self.spans {
            guide.fill(
                AlphaGlyphRole::Fill,
                AlphaUnitKind::Observation,
                AlphaUnit::observation(span.alpha),
                span.alpha.value,
                fill.backend_style((0, 0, 0)),
                fill.get_outline()
                    .is_some_and(|outline| outline.mapped_width().is_some()),
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub(crate) struct WaterfallSpan {
    pub(crate) alpha: ObservationAlpha,
    pub(crate) stage_index: usize,
    pub(crate) series_index: usize,
    pub(crate) stage_key: RawKey,
    pub(crate) series_key: Option<RawKey>,
    pub(crate) measure: WaterfallMeasure,
    pub(crate) value: Option<f64>,
    pub(crate) base: f64,
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) balance: f64,
    pub(crate) start_member_range: (usize, usize),
    pub(crate) end_member_range: (usize, usize),
}

fn exact_to_f64(numerator: BigInt, context: &str) -> Result<f64, Error> {
    let denominator = BigUint::from(1_u8) << 1074_usize;
    signed_ratio(numerator, denominator).map_err(|_| Error::Data(context.into()))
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
) -> Result<&'v PreparedWaterfall, Error> {
    if registered.is_none() {
        return Err(Error::Render(
            "Waterfall requires root-prepared spans".into(),
        ));
    }
    match crate::layout::interior::preference::panel(registered, "Waterfall")?.as_ref() {
        crate::orchestrator::registration::FamilyRef::Waterfall(marks) => Ok(marks),
        _ => Err(Error::Render(
            "Waterfall requires root-prepared spans".into(),
        )),
    }
}

struct BodyGeometry {
    breadth: f64,
    low: f64,
    high: f64,
    connector_room: f64,
}

#[cfg(test)]
mod geometry_tests {
    use super::*;

    #[test]
    fn bar_width_override_rejects_over_one_and_preserves_narrow_positive_width() {
        let mut geom = BodyGeometry {
            breadth: 0.6,
            low: 0.2,
            high: 0.8,
            connector_room: 0.4,
        };
        let err = geom
            .apply_bar_width_override(1.0_f64.next_up())
            .unwrap_err();
        assert!(err.to_string().contains("bar_width"));
        geom.apply_bar_width_override(0.02).unwrap();
        assert_eq!(geom.breadth.to_bits(), 0.02_f64.to_bits());
    }
}

impl BodyGeometry {
    fn new(theme: &crate::text::TextRequestContext<'_, '_>) -> Self {
        let breadth = theme
            .marks
            .get_extents()
            .get_waterfall_body_category_breadth()
            .as_f64();
        let free = 1.0 - breadth;
        let low = free / 2.0;
        let high = 1.0 - low;
        Self {
            breadth,
            low,
            high,
            connector_room: free,
        }
    }

    fn apply_bar_width_override(&mut self, width: f64) -> Result<(), Error> {
        if !width.is_finite() || width <= 0.0 || width > 1.0 {
            return Err(Error::Data(
                format!("waterfall bar_width must be finite and in (0, 1], got {width}").into(),
            ));
        }
        let free = 1.0 - width;
        self.breadth = width;
        self.low = free * 0.5;
        self.high = 1.0 - self.low;
        Ok(())
    }

    /// Sub-band `(bottom, top)` inside a stage track for `(series_index, series_count)`.
    fn sub_band(&self, band: (f64, f64), series_index: usize, series_count: usize) -> (f64, f64) {
        let h = band.1 - band.0;
        let active_low = band.0 + self.low * h;
        let active_high = band.0 + self.high * h;
        if series_count <= 1 {
            return (active_low, active_high);
        }
        let sub_h = (active_high - active_low) / series_count as f64;
        let inset = sub_h * 0.06;
        let b0 = active_low + series_index as f64 * sub_h + inset;
        let b1 = active_low + (series_index + 1) as f64 * sub_h - inset;
        (b0, b1)
    }
}

fn mark_intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = retained(registered)?;
    let labels = &registered
        .expect("prepared Waterfall occurrence")
        .axes
        .categories(1)
        .expect("prepared Waterfall categories")
        .raw;
    if labels.is_empty() || labels.len() != prepared.stage_count {
        return Err(Error::Render(
            "Waterfall categories and scientific spans differ".into(),
        ));
    }

    let body = theme
        .marks
        .get_fills()
        .get_bodies()
        .get_waterfall_bar()
        .backend_style((0, 0, 0));
    let mut geometry = BodyGeometry::new(theme);
    if let Some(bw) =
        registered.and_then(|r| crate::elements::primary_emit::resolve_bar_width_override(r.source))
    {
        geometry.apply_bar_width_override(bw)?;
    }
    let series_count = prepared.series.len().max(1) as f64;
    let mut pitch = 1.0_f64 / 1024.0;
    let mut numeric = 0.0_f64;
    for span in &prepared.spans {
        let ink = crate::render::geometry::rectangular_fill_ink_bounds(&fill_style(
            span.alpha.value,
            body.clone(),
        ))?;
        pitch = pitch.max(crate::layout::interior::ink_pitch(
            series_count / 1024.0,
            geometry.breadth,
        )?);
        if let Some(ink) = ink {
            pitch = pitch.max(crate::layout::interior::ink_pitch(
                (-ink.bottom).max(0.0),
                geometry.low,
            )?);
            pitch = pitch.max(crate::layout::interior::ink_pitch(
                ink.top.max(0.0),
                geometry.low,
            )?);
            numeric = numeric.max(ink.right - ink.left);
        }
    }
    if prepared.show_connectors && prepared.spans.len() > 1 {
        let connector = crate::render::geometry::line_ink_width(
            &theme
                .marks
                .get_strokes()
                .get_connectors()
                .get_waterfall_connector()
                .backend_style(),
        )?;
        pitch = pitch.max(crate::layout::interior::ink_pitch(
            connector,
            geometry.connector_room,
        )?);
        numeric = numeric.max(connector);
    }
    if !prepared.total_candidates.is_empty() {
        numeric = numeric.max(crate::render::geometry::line_ink_width(
            &theme
                .marks
                .get_strokes()
                .get_references()
                .get_waterfall_reference()
                .backend_style(),
        )?);
    }
    let categories = f64::from(
        u32::try_from(labels.len())
            .map_err(|_| Error::Render("Waterfall category count exceeds spatial range".into()))?,
    );
    let height = pitch * categories;
    if !height.is_finite() {
        return Err(Error::Render(
            "Waterfall mark/annotation hard span overflowed".into(),
        ));
    }
    Ok((
        if registered.expect("prepared occurrence").raw_windows()[0].is_none() {
            numeric
        } else {
            0.0
        },
        height,
    ))
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    selected_ranges: Option<[(f64, f64); 2]>,
) -> Result<(f64, f64), Error> {
    let marks = mark_intrinsic_body_minimum(registered, theme)?;
    let axes = crate::orchestrator::root::coordinate_intrinsic(
        intrinsic,
        &crate::orchestrator::root::intrinsic_inputs(registered, theme, operation)?,
    )?
    .minimum(crate::orchestrator::registration::axis_tick_labels_visible(
        registered, 1,
    ));
    let prepared = retained(registered)?;
    if prepared.total_candidates.is_empty() {
        return Ok((marks.0.max(axes.0), marks.1.max(axes.1)));
    }

    let input = registered
        .and_then(|registered| registered.axes.coordinate())
        .ok_or_else(|| Error::Render("Waterfall total axes missing".into()))?;
    let projection = crate::layout::Projection::new(
        selected_ranges.map_or_else(
            || {
                chart
                    .x_axis_spec()
                    .window
                    .map_or(input.ranges()[0], crate::layout::RawWindow::pair)
            },
            |ranges| ranges[0],
        ),
        selected_ranges.map_or_else(
            || {
                chart
                    .y_axis_spec()
                    .window
                    .map_or(input.ranges()[1], crate::layout::RawWindow::pair)
            },
            |ranges| ranges[1],
        ),
        (0.0, 1.0, 0.0, 1.0),
    );
    let totals = &prepared.selected_totals(&projection)?.totals;
    let plans = measure_totals(totals, theme, None, &crate::layout::fit::ROOT_SCOPE)
        .map_err(crate::layout::fit::PlanError::into_error)?;
    let height = plans
        .iter()
        .flatten()
        .map(|plan| plan.occupied_size().1)
        .fold(0.0_f64, f64::max);
    let shelf = if height > 0.0 {
        theme
            .annotations
            .get_waterfall_shelf()
            .lengths(total_shelf_size(&plans, theme))?
            .padding
            .vertical()
            .add_pixels(height)?
            .pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil)?
    } else {
        0.0
    };
    Ok((marks.0.max(axes.0), marks.1.max(axes.1) + shelf))
}

pub(crate) fn natural_body_height(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    intrinsic: &crate::orchestrator::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
    selected_ranges: Option<[(f64, f64); 2]>,
) -> Result<f64, Error> {
    let resources = theme
        .text
        .prepared_font_environment()?
        .operation()
        .map_err(|error| Error::Render(error.to_string().into()))?;
    if registered.is_none() {
        return Err(Error::Render("natural Waterfall rows missing".into()));
    }
    let crate::orchestrator::registration::FamilyRef::Waterfall(marks) =
        crate::layout::interior::preference::panel(registered, "natural Waterfall")?.as_ref()
    else {
        return Err(Error::Render("natural Waterfall rows missing".into()));
    };
    let axes = registered
        .and_then(|registered| registered.axes.coordinate())
        .ok_or_else(|| Error::Render("natural Waterfall axes missing".into()))?;
    let labels = &axes
        .categories(1)
        .expect("prepared Waterfall categories")
        .raw;
    let range = selected_ranges.map_or_else(
        || {
            chart
                .x_axis_spec()
                .window
                .map_or(axes.ranges()[0], crate::layout::RawWindow::pair)
        },
        |ranges| ranges[0],
    );
    let panel = PixelRect::new(0.0, width, 0.0, 1.0);
    let registered_owner = registered.expect("prepared Waterfall occurrence");
    let projection = crate::layout::interior::tracks::projection(
        registered_owner,
        range,
        selected_ranges.map_or_else(
            || {
                chart
                    .y_axis_spec()
                    .window
                    .map_or(axes.ranges()[1], crate::layout::RawWindow::pair)
            },
            |ranges| ranges[1],
        ),
        panel,
    )?;
    registered_owner.data(&resources)?;
    let shelf_height = if marks.total_candidates.is_empty() {
        0.0
    } else {
        plan_annotations(
            &projection,
            panel,
            labels.len() as f64,
            &marks.selected_totals(&projection)?.totals,
            theme,
            &crate::layout::fit::ROOT_SCOPE,
        )
        .map_err(crate::layout::fit::PlanError::into_error)?
        .height
    };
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
        .max(2.0 * theme.typography.axes.tick_label.font_size * labels.len() as f64)
        .max(3.0 * width / 4.0)
        + shelf_height)
}

pub(crate) fn prepare(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
) -> Result<(PreparedWaterfall, Vec<String>, Vec<RawKey>), Error> {
    prepare_scoped(chart, data, None)
}

pub(crate) fn prepare_scoped(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedWaterfall, Vec<String>, Vec<RawKey>), Error> {
    let input = chart
        .waterfall_input()
        .ok_or_else(|| Error::Data("waterfall: input missing".into()))?;
    match input {
        WaterfallInput::Deltas { base, .. } => prepare_deltas(chart, data, *base),
        WaterfallInput::Stages {
            category,
            value,
            measure,
            base,
            ..
        } => prepare_stages(chart, data, category, value, measure, base, facet),
    }
}

/// Shared exact scientific scan for automatic unit extent training (no duplicate f64 pass).
pub(crate) fn exact_extent(
    chart: &PlotDescription,
    source: &crate::units::Unit,
    rows: Option<&[usize]>,
) -> Result<(f64, f64), Error> {
    let input = chart
        .waterfall_input()
        .ok_or_else(|| Error::Data("waterfall: input missing".into()))?;
    let difference = source.difference()?;
    match input {
        WaterfallInput::Deltas { base, deltas, .. } => {
            if !base.is_finite() {
                return Err(Error::Data("waterfall: base value must be finite".into()));
            }
            let convert = deltas
                .get_unit()
                .unwrap_or(&difference)
                .converter_to(&difference)?;
            let mut acc = ExactSeriesAcc::new();
            let mut extent = (*base, *base);
            for row in rows
                .map(<[usize]>::iter)
                .into_iter()
                .flatten()
                .copied()
                .chain(
                    rows.is_none()
                        .then_some(0..deltas.len())
                        .into_iter()
                        .flatten(),
                )
            {
                crate::operation::check()?;
                let raw = deltas
                    .get(row)
                    .flatten()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| {
                        Error::Data(
                            format!("waterfall: expected a finite contribution at row {row}")
                                .into(),
                        )
                    })?;
                let dv = convert.convert(raw)?;
                let step = acc.step(
                    WaterfallMeasure::Relative,
                    *base,
                    Some(dv),
                    &format!("row {row}"),
                )?;
                extent.0 = extent.0.min(step.start).min(step.end);
                extent.1 = extent.1.max(step.start).max(step.end);
            }
            Ok(extent)
        }
        WaterfallInput::Stages {
            category,
            value,
            measure,
            base,
            ..
        } => {
            let val_convert = value
                .get_unit()
                .unwrap_or(&difference)
                .converter_to(&difference)?;
            let base_convert = match base {
                WaterfallBase::Column(col) => {
                    Some(col.get_unit().unwrap_or(source).converter_to(source)?)
                }
                WaterfallBase::Scalar(_) => None,
            };
            let series_col = chart.series_values();
            let mut series_index: HashMap<Option<RawKey>, usize> = HashMap::new();
            let mut accs: Vec<ExactSeriesAcc> = Vec::new();
            let mut extent = (f64::INFINITY, f64::NEG_INFINITY);
            for row in rows
                .map(<[usize]>::iter)
                .into_iter()
                .flatten()
                .copied()
                .chain(
                    rows.is_none()
                        .then_some(0..value.len())
                        .into_iter()
                        .flatten(),
                )
            {
                crate::operation::check()?;
                let Some(&m) = measure.get(row) else {
                    continue;
                };
                let stage_key = category
                    .key_at(row)
                    .unwrap_or_else(|| RawKey::from(row.to_string()));
                let series_key = series_col.and_then(|s| s.key_at(row));
                let idx = if let Some(&existing) = series_index.get(&series_key) {
                    existing
                } else {
                    let next = accs.len();
                    series_index.insert(series_key.clone(), next);
                    accs.push(ExactSeriesAcc::new());
                    next
                };
                let ctx = format_stage_context(&stage_key, series_key.as_ref(), row);
                let row_base = match base {
                    WaterfallBase::Scalar(b) => {
                        if !b.is_finite() {
                            return Err(Error::Data("waterfall: base value must be finite".into()));
                        }
                        *b
                    }
                    WaterfallBase::Column(col) => {
                        let b = col
                            .get(row)
                            .flatten()
                            .filter(|v| v.is_finite())
                            .ok_or_else(|| {
                                Error::Data(
                                    format!("waterfall_stages: missing baseline at {ctx}").into(),
                                )
                            })?;
                        base_convert.as_ref().expect("base converter").convert(b)?
                    }
                };
                let converted_val = match value.get(row).flatten() {
                    Some(v) if v.is_finite() => Some(val_convert.convert(v)?),
                    other => other,
                };
                let step = accs[idx].step(m, row_base, converted_val, &ctx)?;
                extent.0 = extent.0.min(step.start).min(step.end);
                extent.1 = extent.1.max(step.start).max(step.end);
            }
            Ok(extent)
        }
    }
}

struct ExactStep {
    base: f64,
    start: f64,
    end: f64,
    balance: f64,
    value: Option<f64>,
}

struct ExactSeriesAcc {
    base: Option<f64>,
    base_units: BigInt,
    balance_units: BigInt,
    reset_start: usize,
    last_end: f64,
}

impl ExactSeriesAcc {
    const fn new() -> Self {
        Self {
            base: None,
            base_units: BigInt::ZERO,
            balance_units: BigInt::ZERO,
            reset_start: 0,
            last_end: 0.0,
        }
    }

    fn step(
        &mut self,
        measure: WaterfallMeasure,
        row_base: f64,
        raw_val: Option<f64>,
        ctx: &str,
    ) -> Result<ExactStep, Error> {
        let row_base_units = units(row_base)?;
        if let Some(prev_base) = self.base {
            if self.base_units != row_base_units {
                return Err(Error::Data(
                    format!(
                        "waterfall_stages: conflicting baseline {row_base} (expected {prev_base}) at {ctx}"
                    )
                    .into(),
                ));
            }
        } else {
            self.base = Some(row_base);
            self.base_units = row_base_units;
        }
        let group_base = self.base.expect("group base set");
        let (start, end, balance, value) = match measure {
            WaterfallMeasure::Relative => {
                let v = raw_val.filter(|v| v.is_finite()).ok_or_else(|| {
                    Error::Data(
                        format!(
                            "waterfall_stages: relative measure requires a finite value at {ctx}"
                        )
                        .into(),
                    )
                })?;
                let start_val = exact_to_f64(
                    &self.base_units + &self.balance_units,
                    &format!("waterfall_stages: cumulative start overflows at {ctx}"),
                )?;
                self.balance_units += units(v)?;
                let end_val = exact_to_f64(
                    &self.base_units + &self.balance_units,
                    &format!("waterfall_stages: cumulative end overflows at {ctx}"),
                )?;
                let bal_val = exact_to_f64(
                    self.balance_units.clone(),
                    &format!("waterfall_stages: running balance overflows at {ctx}"),
                )?;
                (start_val, end_val, bal_val, Some(v))
            }
            WaterfallMeasure::Absolute => {
                let v = raw_val.filter(|v| v.is_finite()).ok_or_else(|| {
                    Error::Data(
                        format!(
                            "waterfall_stages: absolute measure requires a finite value at {ctx}"
                        )
                        .into(),
                    )
                })?;
                self.balance_units = units(v)?;
                let end_val = exact_to_f64(
                    &self.base_units + &self.balance_units,
                    &format!("waterfall_stages: absolute endpoint overflows at {ctx}"),
                )?;
                (group_base, end_val, v, Some(v))
            }
            WaterfallMeasure::Total => {
                if let Some(v) = raw_val {
                    if v.is_infinite() {
                        return Err(Error::Data(
                            format!("waterfall_stages: non-finite value {v} at {ctx}").into(),
                        ));
                    }
                }
                let end_val = exact_to_f64(
                    &self.base_units + &self.balance_units,
                    &format!("waterfall_stages: total endpoint overflows at {ctx}"),
                )?;
                let bal_val = exact_to_f64(
                    self.balance_units.clone(),
                    &format!("waterfall_stages: total balance overflows at {ctx}"),
                )?;
                (
                    group_base,
                    end_val,
                    bal_val,
                    raw_val.filter(|v| v.is_finite()),
                )
            }
        };
        self.last_end = end;
        Ok(ExactStep {
            base: group_base,
            start,
            end,
            balance,
            value,
        })
    }
}

fn prepare_deltas(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    base: f64,
) -> Result<(PreparedWaterfall, Vec<String>, Vec<RawKey>), Error> {
    let label_col = chart
        .x_col()
        .ok_or_else(|| Error::Data("waterfall: label column not set".into()))?;
    let delta_col = chart
        .y_col()
        .ok_or_else(|| Error::Data("waterfall: delta column not set".into()))?;
    let labels = crate::data::strict_strings(data, label_col, "waterfall")?;
    let deltas = crate::data::strict_finite_f64(data, delta_col, "waterfall")?;
    if labels.is_empty() || labels.len() != deltas.len() {
        return Err(Error::Data(
            "waterfall: labels and deltas must have equal non-zero lengths".into(),
        ));
    }
    if !base.is_finite() {
        return Err(Error::Data("waterfall: base value must be finite".into()));
    }
    data.validate_row_source()?;

    let cat_col = chart
        .automatic_axis_category_values(crate::plots::PlotKind::Waterfall, false)
        .ok_or_else(|| Error::Data("waterfall: stage column missing".into()))?;
    let alpha = chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[])?;

    let mut acc = ExactSeriesAcc::new();
    let mut spans = Vec::new();
    let mut stage_keys = Vec::new();
    crate::data::source::reserve_source(&mut spans, deltas.len())?;
    crate::data::source::reserve_source(&mut stage_keys, deltas.len())?;
    let mut range = (base, base);

    for (index, &delta) in deltas.iter().enumerate() {
        crate::operation::check()?;
        let raw_row = data.row_index(index);
        let stage_key = cat_col
            .key_at(raw_row)
            .ok_or_else(|| Error::Data("waterfall: stage key missing".into()))?;
        let step = acc.step(
            WaterfallMeasure::Relative,
            base,
            Some(delta),
            &format!("source row {}", data.source_row(index)),
        )?;
        range.0 = range.0.min(step.end);
        range.1 = range.1.max(step.end);
        spans.push(WaterfallSpan {
            alpha: ObservationAlpha::resolve(data, &alpha, index)?,
            stage_index: index,
            series_index: 0,
            stage_key: stage_key.clone(),
            series_key: None,
            measure: WaterfallMeasure::Relative,
            value: step.value,
            base: step.base,
            start: step.start,
            end: step.end,
            balance: step.balance,
            start_member_range: (0, 0),
            end_member_range: (0, 0),
        });
        stage_keys.push(stage_key);
    }

    if let Some(points) = chart.estimate_converter(0)? {
        let mut start = points.convert(base)?;
        let converted_base = start;
        for span in &mut spans {
            crate::operation::check()?;
            span.base = converted_base;
            span.start = start;
            span.end = points.convert(span.end)?;
            span.balance = points.signed_difference(span.balance)?;
            if let Some(v) = &mut span.value {
                *v = points.signed_difference(*v)?;
            }
            start = span.end;
        }
        range = points.convert_interval(range)?;
    }

    let final_base = spans[0].start;
    let final_end = spans.last().expect("nonempty contributions").end;
    let total_candidates = if chart.waterfall_terminal_total() {
        let [base_label, terminal_label] = waterfall_total_labels(chart)?;
        vec![(final_base, base_label), (final_end, terminal_label)]
    } else {
        Vec::new()
    };

    let stage_count = labels.len();
    Ok((
        PreparedWaterfall {
            range,
            stage_count,
            is_stages: false,
            series: Vec::new(),
            series_keys: Vec::new(),
            observed_series: Vec::new(),
            series_value_slots: Vec::new(),
            series_segment_starts: Vec::new(),
            spans,
            show_connectors: chart.waterfall_connectors(),
            show_direction_cues: chart.waterfall_direction_cues(),
            total_candidates,
            total_variants: Vec::new(),
        },
        labels,
        stage_keys,
    ))
}

type LastSeriesBar = Option<(usize, f64, (f64, f64))>;

fn prepare_stages(
    chart: &PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    category: &crate::CategoryValues,
    value: &crate::NumericValues,
    measure: &[WaterfallMeasure],
    base: &WaterfallBase,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedWaterfall, Vec<String>, Vec<RawKey>), Error> {
    let total_len = category.len();
    if total_len == 0 || value.len() != total_len || measure.len() != total_len {
        return Err(Error::Data(
            "waterfall_stages: category, value, and measure must have equal non-zero lengths"
                .into(),
        ));
    }
    if let WaterfallBase::Column(base_col) = base {
        if base_col.len() != total_len {
            return Err(Error::Data(
                "waterfall_stages: baseline column length must match category length".into(),
            ));
        }
    }
    let series_col = chart.series_values();
    if let Some(series) = series_col {
        if series.len() != total_len {
            return Err(Error::Data(
                "waterfall_stages: series length must match category length".into(),
            ));
        }
    }
    if let WaterfallBase::Scalar(b) = base {
        if !b.is_finite() {
            return Err(Error::Data("waterfall: base value must be finite".into()));
        }
    }
    let row_count = data.height();
    if row_count == 0 {
        return Err(Error::Data(
            "waterfall_stages: panel has no rows to display".into(),
        ));
    }
    data.validate_row_source()?;

    let alpha = chart.prepare_alpha(AlphaTarget::Fill, AlphaUnitKind::Observation, &[])?;

    let mut stage_labels: Vec<String> = Vec::new();
    let mut stage_keys: Vec<RawKey> = Vec::new();
    let mut stage_index_by_key: HashMap<RawKey, usize> = HashMap::new();

    let mut series_labels: Vec<String> = Vec::new();
    let mut series_keys: Vec<RawKey> = Vec::new();
    let mut series_index_by_key: HashMap<RawKey, usize> = HashMap::new();
    let mut observed_series: Vec<bool> = Vec::new();
    let mut accs: Vec<ExactSeriesAcc> = Vec::new();
    let mut series_value_slots: Vec<Vec<usize>> = Vec::new();
    let mut series_segment_starts: Vec<Vec<usize>> = Vec::new();

    if let Some(series) = series_col {
        if facet.is_some() {
            for r in 0..series.len() {
                crate::operation::check()?;
                let (Some(s_str), Some(s_key)) = (series.get(r).flatten(), series.key_at(r)) else {
                    continue;
                };
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    series_index_by_key.entry(s_key.clone())
                {
                    let pos = series_keys.len();
                    crate::data::source::reserve_source(&mut series_labels, 1)?;
                    crate::data::source::reserve_source(&mut series_keys, 1)?;
                    crate::data::source::reserve_source(&mut observed_series, 1)?;
                    crate::data::source::reserve_source(&mut accs, 1)?;
                    crate::data::source::reserve_source(&mut series_value_slots, 1)?;
                    crate::data::source::reserve_source(&mut series_segment_starts, 1)?;
                    series_labels.push(crate::data::source::copy_source_string(s_str)?);
                    series_keys.push(s_key);
                    entry.insert(pos);
                    observed_series.push(false);
                    accs.push(ExactSeriesAcc::new());
                    series_value_slots.push(Vec::new());
                    series_segment_starts.push(vec![0]);
                }
            }
        }
    } else {
        accs.push(ExactSeriesAcc::new());
        series_value_slots.push(Vec::new());
        series_segment_starts.push(vec![0]);
    }

    let mut seen_pairs: HashSet<(usize, usize)> = HashSet::new();
    let mut spans: Vec<WaterfallSpan> = Vec::new();
    crate::data::source::reserve_source(&mut spans, row_count)?;
    let mut range = (f64::INFINITY, f64::NEG_INFINITY);

    for index in 0..row_count {
        crate::operation::check()?;
        let raw_row = data.row_index(index);
        let source_row = data.source_row(index);

        let stage_str = category.get(raw_row).flatten().ok_or_else(|| {
            Error::Data(
                format!("waterfall_stages: missing stage category at source row {source_row}")
                    .into(),
            )
        })?;
        let stage_key = category.key_at(raw_row).ok_or_else(|| {
            Error::Data(
                format!("waterfall_stages: missing stage key at source row {source_row}").into(),
            )
        })?;
        let stage_index = if let Some(&pos) = stage_index_by_key.get(&stage_key) {
            pos
        } else {
            let pos = stage_keys.len();
            stage_labels.push(crate::data::source::copy_source_string(stage_str)?);
            stage_keys.push(stage_key.clone());
            stage_index_by_key.insert(stage_key.clone(), pos);
            pos
        };

        let (series_index, series_key) = if let Some(series) = series_col {
            let s_str = series.get(raw_row).flatten().ok_or_else(|| {
                Error::Data(
                    format!(
                        "waterfall_stages: missing series at stage {stage_key:?} (source row {source_row})"
                    )
                    .into(),
                )
            })?;
            let s_key = series.key_at(raw_row).ok_or_else(|| {
                Error::Data(
                    format!(
                        "waterfall_stages: missing series key at stage {stage_key:?} (source row {source_row})"
                    )
                    .into(),
                )
            })?;
            let pos = if let Some(&pos) = series_index_by_key.get(&s_key) {
                pos
            } else {
                let pos = series_keys.len();
                let owned = crate::data::source::copy_source_string(s_str)?;
                series_index_by_key.insert(s_key.clone(), pos);
                series_labels.push(owned);
                series_keys.push(s_key.clone());
                observed_series.push(false);
                accs.push(ExactSeriesAcc::new());
                series_value_slots.push(Vec::new());
                series_segment_starts.push(vec![0]);
                pos
            };
            observed_series[pos] = true;
            (pos, Some(s_key))
        } else {
            (0, None)
        };

        let ctx = format_stage_context(&stage_key, series_key.as_ref(), source_row);
        if !seen_pairs.insert((series_index, stage_index)) {
            return Err(Error::Data(
                format!("waterfall_stages: duplicate {ctx}").into(),
            ));
        }

        let row_base = match base {
            WaterfallBase::Scalar(b) => *b,
            WaterfallBase::Column(col) => {
                let b = col.get(raw_row).flatten().ok_or_else(|| {
                    Error::Data(format!("waterfall_stages: missing baseline at {ctx}").into())
                })?;
                if !b.is_finite() {
                    return Err(Error::Data(
                        format!("waterfall_stages: non-finite baseline {b} at {ctx}").into(),
                    ));
                }
                b
            }
        };

        let m = measure[raw_row];
        let raw_val = value.get(raw_row).flatten();
        let acc = &mut accs[series_index];
        let step = acc.step(m, row_base, raw_val, &ctx)?;

        let slots = &mut series_value_slots[series_index];
        let (start_member_range, end_member_range) = match m {
            WaterfallMeasure::Relative => {
                let before = (acc.reset_start, slots.len());
                crate::data::source::reserve_source(slots, 1)?;
                slots.push(raw_row);
                (before, (acc.reset_start, slots.len()))
            }
            WaterfallMeasure::Absolute => {
                acc.reset_start = slots.len();
                let segs = &mut series_segment_starts[series_index];
                if segs.last().copied() != Some(acc.reset_start) {
                    crate::data::source::reserve_source(segs, 1)?;
                    segs.push(acc.reset_start);
                }
                crate::data::source::reserve_source(slots, 1)?;
                slots.push(raw_row);
                ((0, 0), (acc.reset_start, slots.len()))
            }
            WaterfallMeasure::Total => ((0, 0), (acc.reset_start, slots.len())),
        };

        range.0 = range.0.min(step.start).min(step.end);
        range.1 = range.1.max(step.start).max(step.end);

        spans.push(WaterfallSpan {
            alpha: ObservationAlpha::resolve(data, &alpha, index)?,
            stage_index,
            series_index,
            stage_key,
            series_key,
            measure: m,
            value: step.value,
            base: step.base,
            start: step.start,
            end: step.end,
            balance: step.balance,
            start_member_range,
            end_member_range,
        });
    }

    if let Some(points) = chart.estimate_converter(0)? {
        for span in &mut spans {
            crate::operation::check()?;
            span.base = points.convert(span.base)?;
            span.start = points.convert(span.start)?;
            span.end = points.convert(span.end)?;
            span.balance = points.signed_difference(span.balance)?;
            if let Some(v) = &mut span.value {
                *v = points.signed_difference(*v)?;
            }
        }
        for acc in &mut accs {
            if let Some(b) = &mut acc.base {
                *b = points.convert(*b)?;
                acc.last_end = points.convert(acc.last_end)?;
            }
        }
        range = points.convert_interval(range)?;
    }

    let series_display = if series_keys.is_empty() {
        Vec::new()
    } else {
        let labels = chart.get_labels();
        let explicit: Vec<Option<String>> = series_labels
            .iter()
            .zip(&series_keys)
            .map(|(tok, key)| labels.source_explicit_display(tok, key).map(str::to_owned))
            .collect();
        let refs: Vec<(&str, &RawKey, Option<&str>, bool)> = series_labels
            .iter()
            .zip(&series_keys)
            .zip(&explicit)
            .map(|((tok, key), disp)| (tok.as_str(), key, disp.as_deref(), true))
            .collect();
        labels.resolve_key_domain("waterfall series", &refs)?
    };

    let total_candidates = if chart.waterfall_terminal_total() {
        let [base_label, terminal_label] = waterfall_total_labels(chart)?;
        if series_labels.is_empty() {
            let group_base = accs[0].base.unwrap_or(0.0);
            let final_end = accs[0].last_end;
            vec![(group_base, base_label), (final_end, terminal_label)]
        } else {
            let mut out = Vec::new();
            for ((s_label, acc), &present) in series_display.iter().zip(&accs).zip(&observed_series)
            {
                if !present {
                    continue;
                }
                let text = crate::Text::from(crate::data::source::copy_source_string(&format!(
                    "{s_label} {}",
                    terminal_label.as_str()
                ))?);
                out.push((acc.last_end, text));
            }
            out
        }
    } else {
        Vec::new()
    };

    let stage_count = stage_labels.len();
    Ok((
        PreparedWaterfall {
            range,
            stage_count,
            is_stages: true,
            series: series_labels,
            series_keys,
            observed_series,
            series_value_slots,
            series_segment_starts,
            spans,
            show_connectors: chart.waterfall_connectors(),
            show_direction_cues: chart.waterfall_direction_cues(),
            total_candidates,
            total_variants: Vec::new(),
        },
        stage_labels,
        stage_keys,
    ))
}

fn waterfall_total_labels(chart: &PlotDescription) -> Result<[crate::Text; 2], Error> {
    chart.waterfall_labels_spec().map_or_else(
        || {
            Ok::<_, Error>([
                crate::Text::from(crate::data::source::copy_source_string("base")?),
                crate::Text::from(crate::data::source::copy_source_string("total")?),
            ])
        },
        |labels| {
            let [base, terminal] = labels.contents();
            Ok([base.try_copy()?, terminal.try_copy()?])
        },
    )
}

fn bar_color_for_span(
    span: &WaterfallSpan,
    prepared: &PreparedWaterfall,
    series_colors: Option<&crate::theme::CategoryColors>,
    accents: &crate::theme::AccentColors,
) -> Result<(u8, u8, u8), Error> {
    if let Some(colors) = series_colors {
        if let Some(key) = prepared.series_keys.get(span.series_index) {
            return colors.color_key(key);
        }
        if let Some(label) = prepared.series.get(span.series_index) {
            return colors.color(label);
        }
    }
    if !prepared.show_direction_cues {
        return accents.color(0);
    }
    match span.measure {
        WaterfallMeasure::Relative => {
            let negative = if prepared.is_stages {
                span.end < span.start
            } else {
                span.value.unwrap_or(0.0) < 0.0
            };
            accents.color(usize::from(negative))
        }
        WaterfallMeasure::Absolute | WaterfallMeasure::Total => accents.color(2),
    }
}

fn direction_cue_segment(left: f64, right: f64, bottom: f64, top: f64) -> Option<[Point2D; 2]> {
    let dx = right - left;
    let h = (top - bottom).abs();
    if dx.abs() < 1e-6 || h < 1e-6 {
        return None;
    }
    let mid_y = 0.5 * (bottom + top);
    let cue_len = (dx.abs() * 0.35).min(h * 0.45).max(1.5);
    let sign = dx.signum();
    let tip_x = right;
    let tail_x = tip_x - sign * cue_len.min(dx.abs());
    Some([Point2D::new(tail_x, mid_y), Point2D::new(tip_x, mid_y)])
}

pub(crate) fn measure(
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<PlotRenderResult, crate::layout::fit::PlanError> {
    let prepared = retained(Some(context.registered))?;
    let theme = request;

    let labels = &context
        .registered
        .axes
        .categories(1)
        .expect("prepared Waterfall categories")
        .raw;
    let spans = &prepared.spans;
    let x_range = context.axis_range(crate::layout::AxisSide::Bottom)?;
    let panel = context.assignment.local.body;
    let y_range = context.axis_range(crate::layout::AxisSide::Left)?;
    let annotation_projection =
        crate::layout::interior::tracks::projection(context.registered, x_range, y_range, panel)?
            .with_categories([None, Some(labels.len())]);
    let selected_totals = prepared.selected_totals(&annotation_projection)?;
    let annotations = if selected_totals.totals.is_empty() {
        AnnotationPlan {
            items: Vec::new(),
            height: 0.0,
            baselines: Vec::new(),
        }
    } else {
        plan_annotations(
            &annotation_projection,
            panel,
            labels.len() as f64,
            &selected_totals.totals,
            request,
            context.fit_scope,
        )?
    };
    let mark_minimum = mark_intrinsic_body_minimum(Some(context.registered), theme)?;
    let axes_minimum = crate::orchestrator::root::coordinate_intrinsic(
        context.intrinsic(),
        &crate::orchestrator::root::intrinsic_inputs(
            Some(context.registered),
            theme,
            context.operation,
        )?,
    )?
    .minimum(crate::orchestrator::registration::axis_tick_labels_visible(
        Some(context.registered),
        1,
    ));
    if annotations.height > panel.height() - mark_minimum.1.max(axes_minimum.1) {
        return Err(context.fit_scope().failure(crate::layout::fit::FitKind::SpecializedGeometry, format!(
            "waterfall: total annotations require {:.0}px while preserving the traced category tracks; increase chart height or shorten the configured labels",
            annotations.height
        )).into());
    }
    let mut mark_panel = panel;
    mark_panel.y1 -= annotations.height;
    let axes = context
        .registered
        .axes
        .coordinate()
        .ok_or_else(|| Error::Render("Waterfall native axes missing".into()))?;
    let source = context.registered.source;
    let pair = [axes.axis(source, 0), axes.axis(source, 1)];
    let display = &axes
        .categories(1)
        .ok_or_else(|| Error::Render("Waterfall category display missing".into()))?;
    let display = &display.ticks;
    let mut pitch = mark_minimum.1 / labels.len() as f64;
    let width = context.assignment.local.axis_label_width.max(1.0 / 1024.0);
    let tick_appearance = theme.tick_text_appearance(crate::layout::AxisSide::Left);
    if crate::orchestrator::registration::axis_tick_labels_visible(Some(context.registered), 1)
        && !tick_appearance.hidden()
        && !tick_appearance.layout.is_some_and(|request| {
            request
                .instructions()
                .visibility
                .as_ref()
                .is_some_and(crate::text::TextVisibility::reduces)
        })
    {
        let mut heights = crate::data::source::collect_source(display.iter().map(|_| Ok(0.0)))?;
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
            heights[index] = plan.height() + 2.0 * crate::layout::LABEL_CLEARANCE;
        }
        let span = crate::layout::category_label_span(
            &pair[1]
                .authored()
                .expect("coordinate authored intent")
                .category_labels,
            display.len(),
            |index| Ok(heights[index]),
        )?;
        pitch = pitch.max(span / display.len() as f64);
    }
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
    let bands = crate::layout::interior::tracks::assign(
        &specs,
        (mark_panel.y0, mark_panel.y1),
        0.0,
        context.registered.local_ticks(1).0.reversed,
        context.fit_scope(),
    )?;
    let projection = crate::layout::interior::tracks::projection(
        context.registered,
        x_range,
        (0.0, labels.len() as f64),
        mark_panel,
    )?;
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
            .ok_or_else(|| Error::Render("Waterfall series color binding missing".into()))?;
        let levels = prepared.observed_hue_levels(binding.local_values());
        Some(binding.resolve(levels.into_iter(), theme, context.operation)?)
    };
    let accent_count = if prepared.is_stages { 3 } else { 2 };
    let accents = crate::theme::AccentColors::resolve(theme.marks.get_accents(), accent_count)?;
    let series_count = prepared.series.len().max(1);

    let mut bars = Vec::new();
    let mut bar_meta = Vec::new();
    let mut source_rows = Vec::new();
    let mut connectors = Vec::new();
    let mut connector_meta = Vec::new();
    let mut cues = Vec::new();
    crate::data::source::reserve_source(&mut bars, spans.len())?;
    crate::data::source::reserve_source(&mut bar_meta, spans.len())?;
    crate::data::source::reserve_source(&mut source_rows, spans.len())?;

    let mut body_geom = BodyGeometry::new(theme);
    if let Some(bw) =
        crate::elements::primary_emit::resolve_bar_width_override(context.registered.source)
    {
        body_geom.apply_bar_width_override(bw)?;
    }

    let mut last_by_series: Vec<LastSeriesBar> = vec![None; series_count];

    for (index, span) in spans.iter().enumerate() {
        let y0 = span.stage_index as f64 + body_geom.low;
        let y1 = span.stage_index as f64 + body_geom.high;
        let left = layout.projection.project(span.start, y0).0;
        let right = layout.projection.project(span.end, y1).0;
        let band = bands[span.stage_index];
        let (bottom, top) = body_geom.sub_band(band, span.series_index, series_count);
        layout.projection.validate_span(
            crate::layout::AxisSide::Bottom,
            (span.start, span.end),
            (left, right),
            (span.end - span.start).abs() > 0.0,
            "waterfall polygon width",
        )?;
        layout.projection.validate_span(
            crate::layout::AxisSide::Left,
            (y0, y1),
            (bottom, top),
            true,
            "waterfall polygon height",
        )?;
        let color = bar_color_for_span(span, prepared, series_colors.as_deref(), &accents)?;
        bars.push((
            [
                Point2D::new(left, bottom),
                Point2D::new(right, bottom),
                Point2D::new(right, top),
                Point2D::new(left, top),
            ],
            fill_style(
                span.alpha.value,
                theme
                    .marks
                    .get_fills()
                    .get_bodies()
                    .get_waterfall_bar()
                    .backend_style(color),
            ),
        ));
        bar_meta.push(BarMeta {
            stage_key: span.stage_key.clone(),
            series_key: span.series_key.clone(),
            source_row: span.alpha.source_row,
        });
        source_rows.push(span.alpha.source_row);

        if prepared.show_direction_cues
            && !prepared.series.is_empty()
            && span.measure == WaterfallMeasure::Relative
        {
            if let Some(seg) = direction_cue_segment(left, right, bottom, top) {
                cues.push((
                    seg,
                    theme
                        .marks
                        .get_strokes()
                        .get_connectors()
                        .get_waterfall_connector()
                        .backend_style(),
                ));
            }
        }

        if prepared.show_connectors {
            if let Some((prev_idx, prev_end_x, (prev_bottom, prev_top))) =
                last_by_series[span.series_index]
            {
                if span.measure != WaterfallMeasure::Absolute {
                    let (from_y, to_y) = if bottom < prev_bottom {
                        (prev_bottom, top)
                    } else {
                        (prev_top, bottom)
                    };
                    connectors.push((
                        [
                            Point2D::new(prev_end_x, from_y),
                            Point2D::new(prev_end_x, to_y),
                        ],
                        theme
                            .marks
                            .get_strokes()
                            .get_connectors()
                            .get_waterfall_connector()
                            .backend_style(),
                    ));
                    connector_meta.push(ConnectorMeta {
                        row_index: prev_idx,
                        stage_key: spans[prev_idx].stage_key.clone(),
                        series_key: spans[prev_idx].series_key.clone(),
                        source_row: spans[prev_idx].alpha.source_row,
                    });
                }
            }
        }
        last_by_series[span.series_index] = Some((index, right, (bottom, top)));
    }

    let references: Vec<([Point2D; 2], LineStyle)> = prepared
        .total_candidates
        .iter()
        .map(|(value, _)| {
            let (x, y0) = layout.projection.project(*value, 0.0);
            let (_, y1) = layout.projection.project(*value, labels.len() as f64);
            (
                [Point2D::new(x, y0), Point2D::new(x, y1)],
                theme
                    .marks
                    .get_strokes()
                    .get_references()
                    .get_waterfall_reference()
                    .backend_style(),
            )
        })
        .collect();

    let AnnotationPlan {
        items, baselines, ..
    } = annotations;
    let mut text = Vec::new();
    let mut text_targets = Vec::new();
    crate::data::source::reserve_source(&mut text, items.len())?;
    crate::data::source::reserve_source(&mut text_targets, items.len())?;
    for annotation in items {
        text_targets.push(annotation.target);
        let text_plan = annotation.text_plan;
        let mut placement = annotation.placement;
        placement.position.x += annotation.x;
        placement.position.y +=
            layout.projection.panel_box().y1 + annotation.row.map_or(0.0, |row| baselines[row]);
        text.push(PlacedText {
            placement,
            plan: text_plan.translate_paint_region(
                annotation.x,
                layout.projection.panel_box().y1 + annotation.row.map_or(0.0, |row| baselines[row]),
            ),
        });
    }
    let mut payload = WaterfallPayload {
        clip: layout.projection.panel_box(),
        bars,
        bar_meta,
        source_rows,
        connectors,
        connector_meta,
        cues,
        references,
        text,
        text_targets,
        domain_expansions: [None; 2],
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    for (points, style) in &payload.bars {
        geometry.polygon(points, style, Some(clip))?;
    }
    for (points, style) in &payload.connectors {
        geometry.line(points, style, Some(clip))?;
    }
    for (points, style) in &payload.cues {
        geometry.line(points, style, Some(clip))?;
    }
    for (points, style) in &payload.references {
        geometry.line(points, style, Some(clip))?;
    }
    let mut label_ink = crate::render::geometry::GeometrySnapshot::new();

    let raw_windows = context.registered.raw_windows();
    for (index, text) in payload.text.iter_mut().enumerate() {
        let bounds = crate::layout::text::placement::footprint(text.placement, &text.plan)?;
        let region = PixelRect::new(
            if raw_windows[0].is_some() {
                panel.x0
            } else {
                bounds.x0.min(panel.x0)
            },
            if raw_windows[0].is_some() {
                panel.x1
            } else {
                bounds.x1.max(panel.x1)
            },
            mark_panel.y1,
            panel.y1,
        );
        text.plan = crate::layout::text::placement::contain(
            text.plan.clone(),
            text.placement,
            region,
            &context.fit_scope().child(payload.text_targets[index], 0)?,
        )?;
        let mut one = crate::render::geometry::GeometrySnapshot::new();
        one.text(text.placement, &text.plan, None)?;
        label_ink.append(&one)?;
    }
    for text in &payload.text {
        geometry.text(text.placement, &text.plan, None)?;
    }
    let mut full = crate::render::geometry::GeometrySnapshot::new();
    for (points, style) in &payload.bars {
        full.polygon(points, style, None)?;
    }
    for (points, style) in &payload.connectors {
        full.line(points, style, None)?;
    }
    for (points, style) in &payload.cues {
        full.line(points, style, None)?;
    }
    if let Some(bounds) = full
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        if bounds.bottom < clip.y0 || bounds.top > clip.y1 {
            return Err(context
                .fit_scope()
                .failure(
                    crate::layout::fit::FitKind::SpecializedGeometry,
                    "Waterfall painted bars/connectors exceed their assigned category panel",
                )
                .into());
        }
    }
    for (points, style) in &payload.references {
        full.line(points, style, None)?;
    }
    if pair[0].can_expand() {
        if !prepared.total_candidates.is_empty() {
            if let Some(bounds) = label_ink
                .bounds()
                .iter()
                .copied()
                .reduce(crate::render::geometry::GeometryBox::union)
            {
                let totals = prepared
                    .total_candidates
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (v, _)| {
                        (lo.min(*v), hi.max(*v))
                    });
                let requests = crate::layout::interior::automatic_absolute_ink_expansions(
                    [totals, (0.0, labels.len() as f64)],
                    &layout.projection,
                    bounds,
                    [true, false],
                    context.fit_scope(),
                )?;
                payload.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
                    payload.domain_expansions,
                    requests,
                );
            }
        }
        if let Some(bounds) = full
            .bounds()
            .iter()
            .copied()
            .reduce(crate::render::geometry::GeometryBox::union)
        {
            let count = u32::try_from(labels.len()).map_err(|_| {
                Error::Render("Waterfall category count exceeds spatial range".into())
            })?;
            let requests = crate::layout::interior::automatic_absolute_ink_expansions(
                [prepared.range, (0.0, f64::from(count))],
                &layout.projection,
                bounds,
                [true, false],
                context.fit_scope(),
            )?;
            payload.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
                payload.domain_expansions,
                requests,
            );
        }
    }
    result
        .numeric_presentation
        .clone_from(&selected_totals.numeric);
    result.producer_text =
        crate::data::source::collect_source(payload.text.iter().map(|text| Ok(text.clone())))?;
    result.marks = Some(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Waterfall(payload),
            geometry,
        },
    )?);
    Ok(result)
}

/// Measure native `Waterfall` bars, connectors, and base/terminal references directly
/// on an already-assigned host `Projection` (with optional category `slot_remap`) for
/// native scientific overlays (`B04`).
pub(crate) fn measure_overlay_marks(
    chart: &PlotDescription,
    prepared: &PreparedWaterfall,
    projection: &crate::layout::Projection,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<std::sync::Arc<crate::layout::interior::SelectedMarkPlan>, crate::layout::fit::PlanError>
{
    let theme = request;
    let panel = projection.panel_box();
    let spans = &prepared.spans;
    let series_count = prepared.series.len().max(1);
    let accent_count = if prepared.is_stages { 3 } else { 2 };
    let accents = crate::theme::AccentColors::resolve(theme.marks.get_accents(), accent_count)?;
    let mut bars = Vec::new();
    let mut bar_meta = Vec::new();
    let mut source_rows = Vec::new();
    let mut connectors = Vec::new();
    let mut connector_meta = Vec::new();
    let mut cues = Vec::new();
    crate::data::source::reserve_source(&mut bars, spans.len())?;
    crate::data::source::reserve_source(&mut bar_meta, spans.len())?;
    crate::data::source::reserve_source(&mut source_rows, spans.len())?;
    let mut body = BodyGeometry::new(theme);
    if let Some(bw) = crate::elements::primary_emit::resolve_bar_width_override(chart) {
        body.apply_bar_width_override(bw)?;
    }
    let ref_x = spans.first().map_or(0.0, |s| s.base);
    let y_span = |stage_index: usize, series_index: usize| -> (f64, f64) {
        let base_y = stage_index as f64;
        let py0 = projection.project(ref_x, base_y).1;
        let py1 = projection.project(ref_x, base_y + 1.0).1;
        body.sub_band((py0.min(py1), py0.max(py1)), series_index, series_count)
    };
    let mut last_by_series: Vec<LastSeriesBar> = vec![None; series_count];
    for (index, span) in spans.iter().enumerate() {
        let mid_y = span.stage_index as f64 + 0.5;
        let left = projection.project(span.start, mid_y).0;
        let right = projection.project(span.end, mid_y).0;
        let (bottom, top) = y_span(span.stage_index, span.series_index);
        let color = bar_color_for_span(span, prepared, None, &accents)?;
        bars.push((
            [
                Point2D::new(left, bottom),
                Point2D::new(right, bottom),
                Point2D::new(right, top),
                Point2D::new(left, top),
            ],
            fill_style(
                span.alpha.value,
                theme
                    .marks
                    .get_fills()
                    .get_bodies()
                    .get_waterfall_bar()
                    .backend_style(color),
            ),
        ));
        bar_meta.push(BarMeta {
            stage_key: span.stage_key.clone(),
            series_key: span.series_key.clone(),
            source_row: span.alpha.source_row,
        });
        source_rows.push(span.alpha.source_row);
        if prepared.show_direction_cues
            && !prepared.series.is_empty()
            && span.measure == WaterfallMeasure::Relative
        {
            if let Some(seg) = direction_cue_segment(left, right, bottom, top) {
                cues.push((
                    seg,
                    theme
                        .marks
                        .get_strokes()
                        .get_connectors()
                        .get_waterfall_connector()
                        .backend_style(),
                ));
            }
        }
        if prepared.show_connectors {
            if let Some((prev_idx, prev_end_x, (prev_bottom, prev_top))) =
                last_by_series[span.series_index]
            {
                if span.measure != WaterfallMeasure::Absolute {
                    let (from_y, to_y) = if bottom < prev_bottom {
                        (prev_bottom, top)
                    } else {
                        (prev_top, bottom)
                    };
                    connectors.push((
                        [
                            Point2D::new(prev_end_x, from_y),
                            Point2D::new(prev_end_x, to_y),
                        ],
                        theme
                            .marks
                            .get_strokes()
                            .get_connectors()
                            .get_waterfall_connector()
                            .backend_style(),
                    ));
                    connector_meta.push(ConnectorMeta {
                        row_index: prev_idx,
                        stage_key: spans[prev_idx].stage_key.clone(),
                        series_key: spans[prev_idx].series_key.clone(),
                        source_row: spans[prev_idx].alpha.source_row,
                    });
                }
            }
        }
        last_by_series[span.series_index] = Some((index, right, (bottom, top)));
    }
    let references: Vec<([Point2D; 2], LineStyle)> = prepared
        .total_candidates
        .iter()
        .map(|(value, _)| {
            let (x, _) = projection.project(*value, 0.5);
            (
                [Point2D::new(x, panel.y0), Point2D::new(x, panel.y1)],
                theme
                    .marks
                    .get_strokes()
                    .get_references()
                    .get_waterfall_reference()
                    .backend_style(),
            )
        })
        .collect();
    let payload = WaterfallPayload {
        clip: panel,
        bars,
        bar_meta,
        source_rows,
        connectors,
        connector_meta,
        cues,
        references,
        text: Vec::new(),
        text_targets: Vec::new(),
        domain_expansions: [None; 2],
    };
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    for (points, style) in &payload.bars {
        geometry.polygon(points, style, Some(clip))?;
    }
    for (points, style) in &payload.connectors {
        geometry.line(points, style, Some(clip))?;
    }
    for (points, style) in &payload.cues {
        geometry.line(points, style, Some(clip))?;
    }
    for (points, style) in &payload.references {
        geometry.line(points, style, Some(clip))?;
    }
    Ok(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Waterfall(payload),
            geometry,
        },
    )?)
}

#[derive(Debug, Clone)]
struct BarMeta {
    stage_key: RawKey,
    series_key: Option<RawKey>,
    source_row: usize,
}

#[derive(Debug, Clone)]
struct ConnectorMeta {
    row_index: usize,
    stage_key: RawKey,
    series_key: Option<RawKey>,
    source_row: usize,
}

#[derive(Debug)]
pub(crate) struct WaterfallPayload {
    clip: PixelRect,
    bars: Vec<([Point2D; 4], FillStyle)>,
    bar_meta: Vec<BarMeta>,
    source_rows: Vec<usize>,
    connectors: Vec<([Point2D; 2], LineStyle)>,
    connector_meta: Vec<ConnectorMeta>,
    cues: Vec<([Point2D; 2], LineStyle)>,
    references: Vec<([Point2D; 2], LineStyle)>,
    text: Vec<PlacedText>,
    text_targets: Vec<crate::layout::AddressRole>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl WaterfallPayload {
    pub(crate) fn observe_sources(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        round.observe_count(self.source_rows.len())?;
        for &row in &self.source_rows {
            round.observe_count(row)?;
        }
        Ok(())
    }

    pub(crate) fn draw(
        &self,
        _source: &PlotDescription,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        use crate::data::GroupKey;
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::elements::{ElementRole, MemberKey};
        with_clip(backend, self.clip, |backend| {
            for (index, ((points, style), meta)) in self.bars.iter().zip(&self.bar_meta).enumerate()
            {
                let mut bar_tag = PrimaryMarkTag::role(ElementRole::Bar)
                    .with_row(index, Some(meta.source_row))
                    .with_member(MemberKey::stage(meta.stage_key.clone())?);
                if let Some(sk) = meta.series_key.as_ref() {
                    bar_tag = bar_tag.with_group(Some(GroupKey::single(sk.clone())));
                }
                with_mark_tag(backend, &bar_tag, |b| b.draw_polygon(points, style))?;
            }
            for ((points, style), meta) in self.connectors.iter().zip(&self.connector_meta) {
                let mut conn_tag = PrimaryMarkTag::role(ElementRole::Connector)
                    .with_row(meta.row_index, Some(meta.source_row))
                    .with_member(MemberKey::stage(meta.stage_key.clone())?);
                if let Some(sk) = meta.series_key.as_ref() {
                    conn_tag = conn_tag.with_group(Some(GroupKey::single(sk.clone())));
                }
                with_mark_tag(backend, &conn_tag, |b| b.draw_line(points, style))?;
            }
            for (index, (points, style)) in self.cues.iter().enumerate() {
                with_mark_tag(
                    backend,
                    &PrimaryMarkTag::role(ElementRole::Connector).with_row(index, None),
                    |b| b.draw_line(points, style),
                )?;
            }
            for (index, (points, style)) in self.references.iter().enumerate() {
                with_mark_tag(
                    backend,
                    &PrimaryMarkTag::role(ElementRole::ReferenceLine).with_row(index, None),
                    |b| b.draw_line(points, style),
                )?;
            }
            Ok(())
        })?;
        for (index, (target, text)) in self.text_targets.iter().zip(&self.text).enumerate() {
            let (slot, level) = match target {
                crate::layout::AddressRole::WaterfallBaseLabel => (0, "base"),
                crate::layout::AddressRole::WaterfallTerminalLabel => (index, "terminal"),
                _ => unreachable!("waterfall total target"),
            };
            PrimaryMarkTag::role(ElementRole::DataLabel)
                .with_row(slot, None)
                .with_member(MemberKey::level(level)?)
                .draw_label(backend, text)?;
        }
        Ok(())
    }
}

struct Annotation {
    target: crate::layout::AddressRole,
    text_plan: ResolvedTextPlan,
    x: f64,
    placement: PlannedTextPlacement,
    row: Option<usize>,
}

struct AnnotationPlan {
    items: Vec<Annotation>,
    height: f64,
    baselines: Vec<f64>,
}

struct ShelfRow {
    intervals: Vec<(i64, i64)>,
    above: i64,
    below: i64,
}

fn total_target(index: usize, count: usize) -> crate::layout::AddressRole {
    if index == 0 && count == 2 {
        crate::layout::AddressRole::WaterfallBaseLabel
    } else {
        crate::layout::AddressRole::WaterfallTerminalLabel
    }
}

fn measure_totals(
    candidates: &[(f64, Option<crate::Text>)],
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: Option<f64>,
    scope: &crate::layout::fit::FitScope,
) -> Result<Vec<Option<ResolvedTextPlan>>, crate::layout::fit::PlanError> {
    let eligible = crate::data::source::collect_source(
        candidates
            .iter()
            .enumerate()
            .filter(|(_, (_, text))| text.is_some())
            .map(|(index, _)| Ok(index)),
    )?;
    let mut plans = vec![None; candidates.len()];
    let count = candidates.len();
    for &index in &eligible {
        let text = candidates[index].1.as_ref().expect("eligible total");
        let appearance = text.appearance(
            crate::text::TextAppearance::from(&theme.typography.annotations.waterfall_total)
                .layout(theme.text_layouts.total.as_ref()),
        );
        let owner = if index == 0 && count == 2 {
            "waterfall base annotation"
        } else {
            "waterfall terminal annotation"
        };
        let mut request = *theme;
        let capacity = if let Some(width) = width.filter(|_| {
            appearance
                .layout
                .is_some_and(|layout| layout.get_fit().is_some())
        }) {
            request.trial.padding = Some(theme.annotations.get_waterfall_shelf().get_padding());
            crate::layout::maximum_width_quanta(width).map_err(Error::from)?
        } else {
            i64::MAX
        };
        plans[index] = Some(crate::layout::fit::measured(
            crate::layout::text::request::measure_authored_occurrence(
                &request,
                text,
                appearance,
                capacity,
                text.resolved_alignment(crate::text::TextAlignment::Center)
                    .into(),
                owner,
                &scope.child(total_target(index, count), index)?,
                (index, &eligible),
            ),
        )?);
    }
    crate::layout::text::font_fit::uniform_options(theme, &mut plans, scope)?;
    Ok(plans)
}

fn total_shelf_size(
    plans: &[Option<ResolvedTextPlan>],
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> f64 {
    plans
        .iter()
        .flatten()
        .filter(|plan| !plan.lines.is_empty())
        .map(|plan| plan.style.font_size)
        .reduce(f64::max)
        .unwrap_or(theme.typography.annotations.waterfall_total.get_font_size())
}

fn plan_annotations(
    projection: &crate::layout::Projection,
    panel: PixelRect,
    source_y: f64,
    candidates: &[(f64, Option<crate::Text>)],
    request: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<AnnotationPlan, crate::layout::fit::PlanError> {
    let frame = crate::layout::Layout {
        projection: projection.clone(),
        ..crate::layout::Layout::envelope(panel)
    };
    let directional = request.reproject_text(&frame);
    let theme = &directional;
    let mut rows: Vec<ShelfRow> = Vec::new();
    let mut items = Vec::new();
    let mut miss = None;
    let count = candidates.len();
    crate::data::source::reserve_source(&mut items, count)?;
    crate::data::source::reserve_source(&mut rows, count)?;
    let plans = measure_totals(candidates, theme, Some(panel.width()), scope)?;
    let metrics = theme
        .annotations
        .get_waterfall_shelf()
        .lengths(total_shelf_size(&plans, theme))?;
    let gap = metrics
        .gap
        .round(crate::layout::kernel::SpatialRounding::Ceil)?
        .quanta();
    for (index, plan) in plans.into_iter().enumerate() {
        let Some(text_plan) = plan else { continue };
        let target = total_target(index, count);
        let value = candidates[index].0;
        let width = text_plan.occupied_size().0;
        let required_width = metrics
            .padding
            .horizontal()
            .add_pixels(width)?
            .pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil)?;
        if required_width > panel.width()
            && text_plan
                .request
                .as_ref()
                .and_then(|request| request.instructions().overflow.as_ref())
                .is_none_or(|overflow| overflow.failure == crate::text::TextFailure::Error)
        {
            crate::layout::fit::FitFailure::retain_least(&mut miss, scope.child(target, index)?.failure(crate::layout::fit::FitKind::Text, format!(
                "waterfall: total annotation {:?} requires {:.0}px but only {:.0}px is available; increase chart width or shorten the configured label",
                text_plan.original_source(),
                required_width,
                panel.width()
            )));
            continue;
        }
        let (projected_x, _) = projection.project(value, source_y);
        let x_quanta = crate::layout::kernel::nearest_spatial_quanta(projected_x)?;
        let half = crate::render::backend::nearest_even_text_half(text_plan.width_quanta)
            .ok_or_else(|| Error::Render("Waterfall text half width overflow".into()))?;
        let (anchor, offset) = match text_plan.style.alignment {
            PhysicalTextAlignment::Start => (TextAnchor::Start, -half),
            PhysicalTextAlignment::Center => (TextAnchor::Middle, 0),
            PhysicalTextAlignment::End => (TextAnchor::End, text_plan.width_quanta - half),
        };
        let x = x_quanta as f64 / 1024.0;
        let explicit = text_plan
            .request
            .as_ref()
            .is_some_and(|request| request.instructions().anchor.is_some());
        let placement = crate::layout::text::placement::resolve(
            PlannedTextPlacement::baseline(
                Point2D::new(
                    if explicit {
                        0.0
                    } else {
                        offset as f64 / 1024.0
                    },
                    0.0,
                ),
                if explicit { TextAnchor::Middle } else { anchor },
                0.0,
            ),
            &text_plan,
            None,
        )?;
        if text_plan.lines.is_empty() {
            items.push(Annotation {
                target,
                text_plan,
                x,
                placement,
                row: None,
            });
            continue;
        }
        let footprint = crate::layout::text::placement::footprint(placement, &text_plan)?;
        let above = crate::layout::kernel::ceil_spatial_quanta(footprint.y1.max(0.0))?;
        let below = crate::layout::kernel::ceil_spatial_quanta((-footprint.y0).max(0.0))?;
        let lower = crate::layout::kernel::nearest_spatial_quanta(footprint.x0)?;
        let upper = crate::layout::kernel::ceil_spatial_quanta(footprint.x1)?;
        let bounds = (
            x_quanta
                .checked_add(lower)
                .ok_or_else(|| Error::Render("Waterfall label left edge overflow".into()))?,
            x_quanta
                .checked_add(upper)
                .ok_or_else(|| Error::Render("Waterfall label right edge overflow".into()))?,
        );
        let mut row = rows.len();
        for (candidate, occupied) in rows.iter().enumerate() {
            let mut fits = true;
            for &(left, right) in &occupied.intervals {
                if i128::from(bounds.1) + i128::from(gap) > i128::from(left)
                    && i128::from(right) + i128::from(gap) > i128::from(bounds.0)
                {
                    fits = false;
                    break;
                }
            }
            if fits {
                row = candidate;
                break;
            }
        }
        if row == rows.len() {
            rows.push(ShelfRow {
                intervals: Vec::new(),
                above: 0,
                below: 0,
            });
        }
        crate::data::source::reserve_source(&mut rows[row].intervals, 1)?;
        rows[row].intervals.push(bounds);
        rows[row].above = rows[row].above.max(above);
        rows[row].below = rows[row].below.max(below);
        items.push(Annotation {
            target,
            text_plan,
            x,
            placement,
            row: Some(row),
        });
    }
    if let Some(failure) = miss {
        return Err(failure.into());
    }
    let mut baselines = Vec::new();
    crate::data::source::reserve_source(&mut baselines, rows.len())?;
    let mut height = metrics.padding.bottom.times(u32::from(!rows.is_empty()));
    for (index, row) in rows.iter().enumerate() {
        let baseline =
            height.add_quanta(crate::layout::kernel::LayoutScalar::from_quanta(row.below))?;
        baselines
            .push(baseline.pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)?);
        height = baseline
            .add_quanta(crate::layout::kernel::LayoutScalar::from_quanta(row.above))?
            .add_length(if index + 1 == rows.len() {
                &metrics.padding.top
            } else {
                &metrics.row_gap
            });
    }
    let height = height.pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil)?;
    let mut text = crate::data::source::collect_source(items.iter().map(|item| {
        let mut placement = item.placement;
        placement.position.x += item.x;
        placement.position.y += item.row.map_or(0.0, |row| baselines[row]);
        Ok(PlacedText {
            placement,
            plan: item.text_plan.clone(),
        })
    }))?;
    let indices =
        crate::data::source::collect_source(items.iter().enumerate().map(|(i, _)| Ok(i)))?;
    crate::layout::text::visibility::apply(
        &mut text,
        &indices,
        PixelRect::new(panel.x0, panel.x1, 0.0, height),
        false,
        scope,
    )?;
    for (item, text) in items.iter_mut().zip(text) {
        item.text_plan = text
            .plan
            .translate_paint_region(-item.x, -item.row.map_or(0.0, |row| baselines[row]));
    }
    Ok(AnnotationPlan {
        items,
        height,
        baselines,
    })
}
