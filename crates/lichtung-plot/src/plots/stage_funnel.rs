//! Standalone stage funnel plots with width and area geometric encodings,
//! per-series stacking, adjacent connectors, and on-demand value/percentage labels.

use crate::alpha::{
    marks::{fill_style, ObservationAlpha},
    AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::data::RawKey;
use crate::decorations::legend::source::{FillRole, GuideSourceKey};
use crate::layout::{PhysicalTextAlignment, PixelRect, ResolvedTextPlan};
use crate::numeric::set::NumericPresentation;
use crate::orchestrator::registration::CategoricalBinding;
use crate::render::backend::{
    with_clip, Backend, FillStyle, LineStyle, PlacedText, PlannedTextPlacement, Point2D, TextAnchor,
};
use crate::spec::{
    PlotMeasureContext, PlotRenderResult, StageFunnelDenominator, StageFunnelEncoding,
};
use crate::units::Unit;
use crate::{Color, Error, Result};
use std::collections::HashSet;
use std::sync::Arc;

mod geometry;
mod prepare;
mod result;
pub(crate) use prepare::prepare_scoped;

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

#[derive(Clone, Copy)]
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

    /// Prepare both sets once so font discovery and drawing see the same text.
    pub(crate) fn prepare_labels(&mut self, input: StageFunnelLabelsPrepare<'_>) -> Result<()> {
        if !self.show_values && self.percent_denominators.is_empty() {
            self.label_texts.clear();
            self.value_presentation = None;
            self.percent_presentation = None;
            return Ok(());
        }
        let values = self.value_labels(&input)?;
        let percents = self.percentage_labels(&input)?;
        let multi = self.percent_denominators.len() > 1;
        self.label_texts = crate::data::source::collect_source(
            percents.into_iter().enumerate().map(|(i, parts)| {
                let value = values.as_ref().map(|items| items[i].as_str());
                let empty = parts.is_empty();
                let joined = parts
                    .into_iter()
                    .map(|(denom, text)| {
                        if multi {
                            format!("{text} {}", denom.short_label())
                        } else {
                            text
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                Ok(match (value, empty) {
                    (None, true) => None,
                    (Some(v), true) => Some(crate::Text::from(v)),
                    (None, false) => Some(crate::Text::from(joined)),
                    (Some(v), false) => Some(crate::Text::from(format!("{v} ({joined})"))),
                })
            }),
        )?;
        Ok(())
    }

    fn value_labels(
        &mut self,
        input: &StageFunnelLabelsPrepare<'_>,
    ) -> Result<Option<Vec<String>>> {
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
                    Some(unit.format(crate::units::UnitFormat::Unicode)?)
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

        Ok(value_labels)
    }

    fn percentage_labels(
        &mut self,
        input: &StageFunnelLabelsPrepare<'_>,
    ) -> Result<Vec<Vec<(StageFunnelDenominator, String)>>> {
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
        if percent_slots.is_empty() {
            self.percent_presentation = None;
        } else {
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
        }

        Ok(formatted_percents)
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
        .max(2.5 * theme.typography.axes.tick_label.font_size * stage_number(labels.len()))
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
    if prepared.series.is_empty() {
        accents.color(rec.stage_index)
    } else {
        accents.color(rec.series_index)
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
            let t = (stage_number(i) + 0.5) / stage_number(m);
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
        8.0_f64.min((panel_h * 0.20) / stage_number(m - 1))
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
    for (geometry, gap) in prepared
        .stage_geom
        .iter()
        .zip(gaps.into_iter().chain([0.0]))
    {
        let h_i = (geometry.height / total_height_frac) * h_ink;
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
        cursor += if top_to_bottom { -gap } else { gap };
    }
    Ok(bands)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "pixel positions within a validated panel have exactly representable spatial quanta"
)]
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

type Band = (f64, f64);
type Measured<T> = std::result::Result<T, crate::layout::fit::PlanError>;
type Theme<'a, 'b> = crate::text::TextRequestContext<'a, 'b>;

#[expect(
    clippy::cast_precision_loss,
    reason = "stage counts and indices are bounded by the admitted categorical domain"
)]
fn stage_number(n: usize) -> f64 {
    n as f64
}

struct LabelSpace {
    heights: Vec<f64>,
    pitch: f64,
    width: f64,
}

fn label_space(
    context: &PlotMeasureContext<'_, '_>,
    theme: &Theme<'_, '_>,
) -> Measured<LabelSpace> {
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
    let mut pitch = mark_minimum.1 / stage_number(display.len());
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
            tick_heights[index] = crate::layout::panel::TickConstraint::centered_height(&plan)?;
        }
        let span = crate::layout::category_label_span(
            &pair[1]
                .authored()
                .expect("coordinate authored intent")
                .category_labels,
            display.len(),
            |index| Ok(tick_heights[index]),
        )?;
        pitch = pitch.max(span / stage_number(display.len()));
    }

    Ok(LabelSpace {
        heights: tick_heights,
        pitch,
        width,
    })
}

fn width_tracks(
    context: &PlotMeasureContext<'_, '_>,
    theme: &Theme<'_, '_>,
    count: usize,
    pitch: f64,
    top_to_bottom: bool,
) -> Measured<Vec<Band>> {
    let panel = context.assignment.local.body;
    let min = crate::layout::kernel::ceil_spatial_quanta(pitch)?;
    let preferred = min.max(crate::layout::kernel::ceil_spatial_quanta(
        2.0 * theme.typography.axes.tick_label.font_size,
    )?);
    let specs = crate::data::source::collect_source((0..count).map(|_| {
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
    crate::layout::interior::tracks::assign(
        &specs,
        (panel.y0, panel.y1),
        0.0,
        top_to_bottom,
        context.fit_scope(),
    )
}

fn width_bands(tracks: &[Band], theme: &Theme<'_, '_>) -> Vec<Band> {
    let inset = (1.0 - body_breadth(theme)).max(0.) * 0.5;
    tracks
        .iter()
        .map(|&(lo, hi)| {
            let trim = inset * (hi - lo);
            (lo + trim, hi - trim)
        })
        .collect()
}

fn projected_bands(
    prepared: &PreparedStageFunnel,
    projection: &crate::layout::Projection,
) -> Vec<Band> {
    let m = stage_number(prepared.stage_count);
    let total: f64 = prepared.stage_geom.iter().map(|g| g.height).sum();
    let mut position = 0.;
    prepared
        .stage_geom
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let upper = m - stage_number(i);
            let (top, bottom) = match prepared.encoding {
                StageFunnelEncoding::Width => (upper, upper - 1.),
                StageFunnelEncoding::Area if total == 0. => (upper - 0.5, upper - 0.5),
                StageFunnelEncoding::Area => {
                    let top = (1. - position) * m;
                    position += g.height / total;
                    (top, (1. - position) * m)
                }
            };
            let a = projection.project(0., top).1;
            let b = projection.project(0., bottom).1;
            (a.min(b), a.max(b))
        })
        .collect()
}

fn validate_axes(nonlinear: bool, broken: bool) -> Result<()> {
    if nonlinear || broken {
        return Err(Error::Data(
            "stage_funnel: proportional widths and areas require linear axes without axis breaks"
                .into(),
        ));
    }
    Ok(())
}

pub(crate) fn measure(
    context: &PlotMeasureContext<'_, '_>,
    theme: &Theme<'_, '_>,
) -> Measured<PlotRenderResult> {
    let prepared = retained(Some(context.registered))?;
    let panel = context.assignment.local.body;
    let (x, _) = context.registered.local_ticks(0);
    let (y, _) = context.registered.local_ticks(1);
    validate_axes(
        x.scale.is_nonlinear() || y.scale.is_nonlinear(),
        !x.breaks.is_empty() || !y.breaks.is_empty(),
    )?;
    let top_to_bottom = !y.reversed;
    let windowed = context.registered.raw_windows()[1].is_some();
    let LabelSpace {
        heights,
        pitch,
        width,
    } = label_space(context, theme)?;
    let projection = crate::layout::interior::tracks::projection(
        context.registered,
        context.axis_range(crate::layout::AxisSide::Bottom)?,
        if windowed {
            context.axis_range(crate::layout::AxisSide::Left)?
        } else {
            (0., stage_number(prepared.stage_count))
        },
        panel,
    )?;
    let tracks = if windowed {
        projected_bands(prepared, &projection)
    } else {
        match prepared.encoding {
            StageFunnelEncoding::Width => {
                width_tracks(context, theme, prepared.stage_count, pitch, top_to_bottom)?
            }
            StageFunnelEncoding::Area => compute_area_bands(
                prepared,
                panel,
                top_to_bottom,
                &heights,
                context.fit_scope(),
            )?,
        }
    };
    // Area bands can be shorter than their tick labels, including zero
    // height. Keep the exact mark edges and give the tick its own cell at
    // the same center, allowing for clearance even on suppressed ticks.
    let label_cells;
    let cells = if prepared.encoding == StageFunnelEncoding::Area {
        label_cells = crate::data::source::collect_source(tracks.iter().zip(&heights).map(
            |(&(low, high), &height)| {
                let center = f64::midpoint(low, high);
                // The label snaps to CSS quanta while the area center remains
                // continuous. Reserve one quantum for the snapped placement.
                let half = (height / 2.).max(crate::layout::LABEL_CLEARANCE) + 1. / 1024.;
                Ok((low.min(center - half), high.max(center + half)))
            },
        ))?;
        &label_cells
    } else {
        &tracks
    };
    let mut result = crate::layout::interior::InteriorRoute::measure_pair(
        context,
        theme,
        projection,
        Some((cells, width)),
    )?;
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

    let mut payload = stage_marks(
        prepared,
        &result.layout.projection,
        theme,
        &tracks,
        series_colors.as_deref(),
    )?;
    payload.place_labels(context, theme, prepared)?;
    result.numeric_presentation = prepared
        .value_presentation
        .clone()
        .or_else(|| prepared.percent_presentation.clone());
    result.producer_text =
        crate::data::source::collect_source(payload.data_labels.iter().map(|t| Ok(t.clone())))?;
    result.marks = Some(payload.plan()?);
    Ok(result)
}

fn stage_marks(
    prepared: &PreparedStageFunnel,
    projection: &crate::layout::Projection,
    theme: &Theme<'_, '_>,
    tracks: &[Band],
    series_colors: Option<&crate::theme::CategoryColors>,
) -> Result<StageFunnelPayload> {
    let accent_count = if prepared.series.is_empty() {
        prepared.stage_count
    } else {
        prepared.series.len()
    };
    let accents = crate::theme::AccentColors::resolve(theme.marks.get_accents(), accent_count)?;
    let inner;
    let bands = match prepared.encoding {
        StageFunnelEncoding::Width => {
            inner = width_bands(tracks, theme);
            &inner[..]
        }
        StageFunnelEncoding::Area => tracks,
    };
    let mut payload = StageFunnelPayload {
        clip: projection.panel_box(),
        polygons: Vec::new(),
        stage_meta: Vec::new(),
        connectors: Vec::new(),
        connector_meta: Vec::new(),
        data_labels: Vec::new(),
        label_meta: Vec::new(),
        domain_expansions: [None; 2],
    };
    crate::data::source::reserve_source(&mut payload.polygons, prepared.records.len())?;
    crate::data::source::reserve_source(&mut payload.stage_meta, prepared.records.len())?;
    let mut previous = vec![None; prepared.series.len().max(1)];
    let project =
        |x: f64, y| Point2D::new(projection.project(x * HORIZONTAL_FILL_FACTOR, 0.5).0, y);
    let body = theme.marks.get_fills().get_bodies().get_waterfall_bar();
    for rec in &prepared.records {
        crate::operation::check()?;
        let (lo, hi) = bands[rec.stage_index];
        let (lead, trail) = if projection.y_reversed() {
            (lo, hi)
        } else {
            (hi, lo)
        };
        let g = rec.geometry;
        let ring = [
            project(g.top_left, lead),
            project(g.top_right, lead),
            project(g.bottom_right, trail),
            project(g.bottom_left, trail),
        ];
        let color = stage_fill_color(rec, prepared, series_colors, &accents)?;
        let style = fill_style(rec.alpha.value, body.backend_style(color));
        let index = payload.polygons.len();
        payload.polygons.push((ring, style));
        payload.stage_meta.push(StageMeta {
            row_slot: rec.alpha.slot,
            source_row: rec.alpha.source_row,
            stage_key: rec.stage_key.clone(),
            series_key: rec.series_key.clone(),
        });
        if prepared.show_connectors {
            if let Some(prev) = previous[rec.series_index].replace(index) {
                payload.link(prev, ring, theme)?;
            }
        }
    }
    Ok(payload)
}

impl StageFunnelPayload {
    fn link(&mut self, prev: usize, ring: [Point2D; 4], theme: &Theme<'_, '_>) -> Result<()> {
        let before = self.polygons[prev].0;
        let stroke = theme
            .marks
            .get_strokes()
            .get_connectors()
            .get_waterfall_connector()
            .backend_style();
        for (a, b) in [(before[3], ring[0]), (before[2], ring[1])] {
            if points_separated(a, b) {
                crate::data::source::push_source(&mut self.connectors, ([a, b], stroke.clone()))?;
                crate::data::source::push_source(
                    &mut self.connector_meta,
                    self.stage_meta[prev].clone(),
                )?;
            }
        }
        Ok(())
    }
    fn place_labels(
        &mut self,
        context: &PlotMeasureContext<'_, '_>,
        theme: &Theme<'_, '_>,
        prepared: &PreparedStageFunnel,
    ) -> Measured<()> {
        let panel = self.clip;
        let contrast = theme.text_contrast()?;
        for (rec_idx, (points, style)) in self.polygons.iter().enumerate() {
            let Some(text) = prepared.label_texts.get(rec_idx).and_then(Option::as_ref) else {
                continue;
            };
            let [tl, tr, br, bl] = points;
            let center_x = 0.25 * (tl.x + tr.x + bl.x + br.x);
            let center_y = tl.y.midpoint(bl.y);
            if !(panel.x0..=panel.x1).contains(&center_x)
                || !(panel.y0..=panel.y1).contains(&center_y)
            {
                continue;
            }
            let mid_w = 0.5 * ((tr.x - tl.x).abs() + (br.x - bl.x).abs());
            let bg = if mid_w >= 8. && (tl.y - bl.y).abs() >= 8. {
                style.color
            } else {
                Color::TRANSPARENT
            };
            let text_theme = contrast.select(bg);
            let max_w = panel.width().max(1.0);
            let plan = crate::layout::fit::measured(crate::layout::fit::single_authored(
                theme,
                text,
                text_theme.into(),
                max_w,
                PhysicalTextAlignment::Center,
                "stage_funnel data label",
                &context
                    .fit_scope()
                    .child(crate::layout::AddressRole::StageFunnelLabel, rec_idx)?,
            ))?;
            let placed = place_centered_label(&plan, center_x, center_y, panel)?;

            crate::data::source::push_source(&mut self.data_labels, placed)?;
            crate::data::source::push_source(
                &mut self.label_meta,
                self.stage_meta[rec_idx].clone(),
            )?;
        }
        Ok(())
    }
    fn plan(self) -> Result<Arc<crate::layout::interior::SelectedMarkPlan>> {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        let clip = crate::render::backend::validate_clip_region(self.clip)?.panel();
        for (points, style) in &self.polygons {
            geometry.polygon(points, style, Some(clip))?;
        }
        for (points, style) in &self.connectors {
            geometry.line(points, style, Some(clip))?;
        }
        for label in &self.data_labels {
            geometry.text(label.placement, &label.plan, Some(clip))?;
        }

        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::StageFunnel(self),
            geometry,
        })
    }
}

pub(crate) fn measure_overlay_marks(
    _chart: &PlotDescription,
    prepared: &PreparedStageFunnel,
    projection: &crate::layout::Projection,
    theme: &Theme<'_, '_>,
) -> Measured<Arc<crate::layout::interior::SelectedMarkPlan>> {
    validate_axes(
        projection.x_scale().is_nonlinear() || projection.y_scale().is_nonlinear(),
        !projection.x_breaks().is_empty() || !projection.y_breaks().is_empty(),
    )?;
    let tracks = match prepared.encoding {
        StageFunnelEncoding::Width => projected_bands(prepared, projection),
        StageFunnelEncoding::Area => compute_area_bands(
            prepared,
            projection.panel_box(),
            !projection.y_reversed(),
            &vec![0.; prepared.stage_count],
            &crate::layout::fit::ROOT_SCOPE,
        )?,
    };
    Ok(stage_marks(prepared, projection, theme, &tracks, None)?.plan()?)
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
        round.observe_count(self.stage_meta.len())?;
        for meta in &self.stage_meta {
            let row = meta.source_row;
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
