//! Shared data preparation for vertical and horizontal bar plots.

#![allow(clippy::cast_precision_loss)]

use crate::alpha::{
    marks::{fill_style, line_style},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::data::{
    category::CategoryKey, source::sort_source_by, GroupDimension, PlotData, RawKey,
};
use crate::input::AxisValues;
use crate::Error;

use crate::builder::PlotDescription;
use crate::coordinates::{CategoryOrder, ValueSort};
use crate::decorations::legend::source::{FillRole, LiteralDomain};
use crate::decorations::legend::{GuideEntryIdentity, GuideSourceKey};
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::{ElementRole, LayerSlot, MemberKey};
use crate::orchestrator::registration::CategoricalBinding;
use crate::render::backend::{FillStyle, PointStyle};
use crate::spec::{BarInput, BarSource, ErrorBarKind};
use crate::stats::cell::{self, validate_sample_statistic, CellKey, FacetIdentity, Observations};
use crate::stats::stat_error;
use crate::stats::{SampleRows, SampleView, Summary};
use crate::theme::{AccentColors, CategoryColors};
#[cfg(test)]
use crate::Plot;

/// Bar arrangement mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarMode {
    /// One aggregate bar per x category.
    Single,
    /// One bar per x category and series, dodged side-by-side.
    Grouped,
    /// One additive segment per x category and series.
    Stacked,
}

fn reduces_rows(chart: &PlotDescription) -> bool {
    mode(chart) == BarMode::Stacked
        || chart
            .bar_input()
            .is_some_and(|input| input.is_samples() || input.is_counts())
}

pub(crate) struct BarSignificance {
    pub(crate) appearance: crate::theme::annotation::EffectiveSignificance,
}

impl BarSignificance {
    pub(crate) fn new(
        chart: &PlotDescription,
        theme: &crate::text::TextRequestContext<'_, '_>,
        _horizontal: bool,
    ) -> Result<Self, Error> {
        Ok(Self {
            appearance: theme.effective_significance(chart.significance_mark_style_override())?,
        })
    }
}

/// Preserve actual occupied slots on the categorical axis; absent series
/// combinations never become bars, while scientific zero segments still do.
#[expect(
    clippy::too_many_lines,
    reason = "one categorical scan accounts for bar bodies, uncertainty caps, and supplemental points in either orientation"
)]
pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let registered = registered.expect("prepared Bar occurrence");
    let prepared = retained(Some(registered.family.as_ref()))?;
    let series = &prepared.series;
    let horizontal = matches!(
        chart.kind(),
        crate::plots::PlotKind::HorizontalBar | crate::plots::PlotKind::StackedHorizontalBar
    );
    let groups = registered
        .axes
        .groups(usize::from(horizontal))
        .expect("prepared Bar categories");
    let categories_count = groups.raw.len();
    if categories_count == 0 || prepared.bars.is_empty() {
        return Err(Error::Render(
            "bar intrinsic has no prepared category or segment".into(),
        ));
    }
    let slots = geometry::slot_geometries(chart, registered, prepared, horizontal, None)?;
    let body = theme
        .marks
        .get_fills()
        .get_bodies()
        .get_bar_body()
        .backend_style((0, 0, 0));
    let mut pitch = 1.0_f64 / 1024.0;
    let mut numeric = 0.0_f64;
    let pitch_for_room =
        |pitch: &mut f64, room: geometry::SlotAffine, ink: f64| -> Result<(), Error> {
            if ink <= 0.0 || room.fixed <= 0.0 {
                return Ok(());
            }
            let needed = (ink - room.pixels) / room.fixed;
            if !needed.is_finite() {
                return Err(Error::Render(
                    "bar containing pitch exceeds spatial range".into(),
                ));
            }
            *pitch = pitch.max(needed);
            Ok(())
        };
    let pitch_for_quantity = |pitch: &mut f64, quantity: geometry::SlotAffine, quantum: f64| {
        if quantity.fixed <= 0.0 {
            return;
        }
        let needed = (quantum - quantity.pixels) / quantity.fixed;
        if needed.is_finite() {
            *pitch = pitch.max(needed);
        }
    };
    for (bar, geometry) in prepared.bars.iter().zip(&slots) {
        let body = fill_style(bar.fill_alpha, body.clone());
        let body_ink = crate::render::geometry::rectangular_fill_ink_bounds(&body)?;
        let outline = crate::render::geometry::rectangular_fill_ink_outset(&body)?;
        numeric = numeric.max(if horizontal { outline.0 } else { outline.1 });
        let interval = crate::render::geometry::line_ink_width(&line_style(
            bar.line_alpha,
            theme
                .marks
                .get_strokes()
                .get_summaries()
                .get_uncertainty()
                .backend_style(),
        ))?;
        if bar.category_index >= categories_count
            || bar.series_index.is_some_and(|index| index >= series.len())
        {
            return Err(Error::Render(
                "bar occupied slot exceeds prepared category/series".into(),
            ));
        }
        pitch_for_quantity(&mut pitch, geometry.width, 1.0 / 1024.0);
        if geometry.width.fixed <= 0.0 && geometry.width.pixels <= 0.0 {
            return Err(Error::Render(
                "bar width rule leaves no positive width".into(),
            ));
        }
        if geometry.width.pixels < 0.0 && geometry.width.fixed > 0.0 {
            pitch = pitch.max(-geometry.width.pixels / geometry.width.fixed);
        }
        let category_fixed = geometry::SlotAffine::fixed(bar.category_index as f64);
        let category_after = geometry::SlotAffine::fixed((bar.category_index + 1) as f64);
        if let Some(subslot) = geometry.fit_limit {
            let gap = geometry.gap.unwrap_or_default();
            let total = geometry.width.add(gap);
            let available = subslot.sub(total);
            if available.fixed > 0. && available.pixels < 0. {
                pitch = pitch.max(-available.pixels / available.fixed);
            }
        }
        if let Some(ink) = body_ink {
            let (low, high) = if horizontal {
                (ink.bottom, ink.top)
            } else {
                (ink.left, ink.right)
            };
            pitch_for_room(
                &mut pitch,
                geometry.left.sub(category_fixed),
                (-low).max(0.0),
            )?;
            pitch_for_room(
                &mut pitch,
                category_after.sub(geometry.right),
                high.max(0.0),
            )?;
        }
        if bar.drawn_interval().is_some() && interval > 0.0 {
            let cap_ratio = theme
                .marks
                .get_extents()
                .get_categories()
                .get_uncertainty_cap_ratio()
                .as_f64();
            let cap_half = geometry.width.scale(cap_ratio);
            pitch_for_quantity(&mut pitch, cap_half.scale(2.0), 1.0 / 1024.0);
            pitch_for_room(
                &mut pitch,
                geometry.center.sub(category_fixed).sub(cap_half),
                interval / 2.0,
            )?;
            pitch_for_room(
                &mut pitch,
                category_after.sub(geometry.center).sub(cap_half),
                interval / 2.0,
            )?;
            numeric = numeric.max(interval);
        }
    }
    for point in &prepared.points {
        if point.category_index >= categories_count
            || point
                .series_index
                .is_some_and(|index| index >= series.len())
        {
            return Err(Error::Render(
                "bar supplemental point exceeds prepared category/series".into(),
            ));
        }
        let center = slots[point.entity_index].center;
        let category_fixed = geometry::SlotAffine::fixed(point.category_index as f64);
        let category_after = geometry::SlotAffine::fixed((point.category_index + 1) as f64);
        if let Some(ink) = crate::render::geometry::point_ink_bounds(&point.style)? {
            let (low, high) = if horizontal {
                (ink.bottom, ink.top)
            } else {
                (ink.left, ink.right)
            };
            pitch_for_room(&mut pitch, center.sub(category_fixed), (-low).max(0.0))?;
            pitch_for_room(&mut pitch, category_after.sub(center), high.max(0.0))?;
            numeric = numeric.max(if horizontal {
                ink.right - ink.left
            } else {
                ink.top - ink.bottom
            });
        }
    }
    let categories = f64::from(
        u32::try_from(categories_count)
            .map_err(|_| Error::Render("bar category count exceeds coordinate range".into()))?,
    );
    let categorical = pitch * categories;
    if !categorical.is_finite() {
        return Err(Error::Render("bar category hard span overflowed".into()));
    }
    let numeric = if (if horizontal {
        registered.raw_windows()[0]
    } else {
        registered.raw_windows()[1]
    })
    .is_none()
    {
        numeric
    } else {
        0.0
    };
    Ok(if horizontal {
        (numeric, categorical)
    } else {
        (categorical, numeric)
    })
}

mod extent;
pub(crate) mod geometry;
mod projected;
pub(crate) use projected::{BarProjector, Paint};
pub(crate) mod labels;
mod measurements;
pub(crate) mod result;
pub(crate) use extent::{ResolvedBaseline, ResolvedGap, ResolvedWidth};
pub(crate) use geometry::prepare_entities;

#[derive(Debug, Clone)]
pub(crate) struct BarScientific {
    pub(crate) value: f64,
    pub(crate) slots: std::sync::Arc<[usize]>,
    pub(crate) endpoint: Option<BarEndpoint>,
}

#[derive(Debug, Clone)]
pub(crate) enum BarEndpoint {
    Date(crate::data::Date),
    Instant(crate::data::Timestamp),
    Duration(crate::data::Duration, crate::data::DurationUnit),
}

fn retain_scientific_slot(slots: &mut Vec<usize>, capture: bool, row: usize) -> Result<(), Error> {
    if capture {
        if slots.len() == slots.capacity() {
            crate::data::source::reserve_source(slots, slots.len().max(1))?;
        }
        slots.push(row);
    }
    Ok(())
}

fn first_scientific_slot(capture: bool, row: usize) -> Result<Vec<usize>, Error> {
    let mut slots = Vec::new();
    retain_scientific_slot(&mut slots, capture, row)?;
    Ok(slots)
}

/// Exact original temporal endpoints retained for temporal bar label formatting and picking.
#[derive(Debug, Clone)]
pub(crate) enum TemporalBarEndpoints {
    /// Gregorian calendar dates in integer days since Unix epoch (`end_days` is `None` for fractional-day heights).
    Date {
        start_days: i128,
        end_days: Option<i128>,
    },
    /// Exact UTC instants in nanoseconds with optional original display timezone.
    Instant {
        start_ns: i128,
        end_ns: i128,
        zone: Option<crate::data::TimeZone>,
    },
    /// Exact elapsed durations in nanoseconds with display unit.
    Duration {
        start_ns: i128,
        end_ns: i128,
        unit: crate::data::DurationUnit,
    },
}

/// A prepared bar or stacked-bar segment in data coordinates.
#[derive(Debug, Clone)]
pub(crate) struct PreparedBar {
    /// Index into the owning categorical axis's raw domain.
    pub(crate) category_index: usize,
    /// Optional index into the owning policy's positioned group domain.
    pub(crate) series_index: Option<usize>,
    /// Raw color identity, independent of local or parent palette order.
    pub(crate) hue_key: Option<CategoryKey>,
    /// Start value on the numeric axis.
    pub(crate) start: f64,
    /// End value on the numeric axis.
    pub(crate) end: f64,
    /// Signed segment span on the value axis in display units.
    pub(crate) segment: f64,
    /// Optional exact temporal segment duration.
    pub(crate) temporal_segment: Option<(crate::data::Duration, crate::data::DurationUnit)>,
    /// Optional exact temporal endpoints for temporal value axes.
    pub(crate) temporal_endpoints: Option<TemporalBarEndpoints>,
    /// Original prepared entity slot before category reordering.
    pub(crate) entity_slot: usize,
    /// Whether the aggregate is nonzero before cumulative stack addition.
    pub(crate) nonzero: bool,
    /// Optional explicit lower and upper interval endpoints around `end`.
    pub(crate) interval: Option<(f64, f64)>,
    pub(crate) first_row: Option<usize>,
    draw_interval: bool,
    pub(crate) scientific: Option<BarScientific>,
    pub(crate) line_alpha: Option<ResolvedAlpha>,
    pub(crate) fill_alpha: Option<ResolvedAlpha>,
    pub(crate) width: Option<ResolvedWidth>,
    pub(crate) gap: Option<ResolvedGap>,
    pub(crate) baseline: Option<ResolvedBaseline>,
}

impl PreparedBar {
    pub(crate) fn observation(
        &self,
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
    ) -> Option<(usize, Option<usize>)> {
        let row = self.first_row?;
        let input = chart.bar_input()?;
        if input.is_samples() || input.is_counts() {
            return None;
        }
        let slot = data.row_index(row);
        Some((slot, chart.source_row_map().and_then(|ids| ids.get(slot))))
    }

    pub(crate) fn drawn_interval(&self) -> Option<(f64, f64)> {
        self.interval.filter(|_| self.draw_interval)
    }
}

/// One attached significance label resolved to a rendered bar or category cluster.
#[derive(Debug, Clone)]
pub(crate) struct PreparedBarSignificance {
    pub(crate) source_index: usize,
    pub(crate) category_index: usize,
    pub(crate) series_index: Option<usize>,
    pub(crate) edge: f64,
    pub(crate) positive: bool,
    pub(crate) label: String,
}

/// One strict supplemental point resolved to an ordinary bar anchor.
#[derive(Debug, Clone)]
pub(crate) struct PreparedBarPoint {
    pub(crate) entity_index: usize,
    pub(crate) layer_index: usize,
    pub(crate) row_index: usize,
    pub(crate) category_index: usize,
    pub(crate) series_index: Option<usize>,
    pub(crate) value: f64,
    pub(crate) style: PointStyle,
}

/// Prepared bar data and metadata shared by both orientations.
#[derive(Debug, Clone)]
pub(crate) struct PreparedBars {
    pub(crate) series: Vec<String>,
    /// Prepared bars/segments.
    pub(crate) bars: Vec<PreparedBar>,
    /// Numeric value range including zero and CI/stack extents.
    pub(crate) value_range: (f64, f64),
    /// Additional position training only; unpainted samples have no ink.
    sample_range: Option<(f64, f64)>,
    /// Supplemental points at resolved category/series centers.
    pub(crate) points: Vec<PreparedBarPoint>,
    /// Significance labels attached to exact bar/category anchors.
    pub(crate) significance: Vec<PreparedBarSignificance>,
    /// Optional prepared bar-entity labels.
    pub(crate) bar_labels: Option<labels::PreparedBarLabels>,
}

impl PreparedBars {
    fn new(bars: Vec<PreparedBar>, sample_range: Option<(f64, f64)>) -> crate::Result<Self> {
        Ok(Self {
            series: Vec::new(),
            value_range: value_range(&bars)?,
            sample_range,
            bars,
            points: Vec::new(),
            significance: Vec::new(),
            bar_labels: None,
        })
    }

    pub(crate) fn training_range(&self) -> (f64, f64) {
        let (lo, hi) = self.value_range;
        self.sample_range
            .map_or((lo, hi), |(min, max)| (lo.min(min), hi.max(max)))
    }

    fn uniform_fill_alpha(&self, role: f64) -> crate::Result<Option<f64>> {
        let effective = |bar: &PreparedBar| bar.fill_alpha.map_or(role, |fill| fill.alpha);
        let Some(first) = self.bars.first().map(effective) else {
            return Ok(None);
        };
        for chunk in self.bars.chunks(128) {
            crate::operation::check()?;
            if chunk
                .iter()
                .any(|bar| effective(bar).to_bits() != first.to_bits())
            {
                return Ok(None);
            }
        }
        Ok(Some(first))
    }

    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        categories: &[String],
        series: &[String],
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let fill = theme.marks.get_fills().get_bodies().get_bar_body();
        for bar in &self.bars {
            let unit = AlphaUnit::aggregate(
                chart,
                &categories[bar.category_index],
                bar.series_index.map(|index| series[index].as_str()),
            )?;
            guide.fill(
                AlphaGlyphRole::Fill,
                AlphaUnitKind::Aggregate,
                unit.clone(),
                bar.fill_alpha,
                fill.backend_style((0, 0, 0)),
                fill.get_outline()
                    .is_some_and(|outline| outline.mapped_width().is_some()),
            )?;
            if bar.drawn_interval().is_some()
                && !matches!(
                    chart.kind(),
                    crate::plots::PlotKind::StackedBar
                        | crate::plots::PlotKind::StackedHorizontalBar
                )
            {
                guide.line(
                    AlphaGlyphRole::Line,
                    AlphaUnitKind::Aggregate,
                    unit,
                    bar.line_alpha,
                    theme
                        .marks
                        .get_strokes()
                        .get_summaries()
                        .get_uncertainty()
                        .backend_style(),
                    false,
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn observed_hue_levels<'a>(
        &'a self,
        hues: impl Iterator<Item = &'a str> + 'a,
    ) -> impl Iterator<Item = &'a str> {
        hues.filter(|hue| {
            self.bars.iter().any(|bar| {
                bar.hue_key
                    .as_ref()
                    .is_some_and(|key| key.as_ref().value == *hue)
            })
        })
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.bars.len() as u128
    }
}

/// Position-only bars have no native categorical guide. Keep authored guide
/// references and independent color channels on the regular color path.
pub(crate) fn position_accent(
    panel: &crate::orchestrator::registration::PlotRegistrationBuild<'_>,
) -> crate::Result<Option<crate::theme::OpaqueColor>> {
    use crate::guides::LegendGroupKind;
    use crate::orchestrator::registration::PreparedFamily;
    use crate::plots::PlotKind;

    let Some(PreparedFamily::Bars {
        kind: PlotKind::Bar | PlotKind::HorizontalBar,
        mode: BarMode::Single,
        marks,
    }) = panel.family.as_ref()
    else {
        return Ok(None);
    };
    let source = panel.source;
    if source.hue_col().is_some()
        || source.group_col().is_some()
        || source.colors_by_sign()
        || source.point_color_spec().is_some()
    {
        return Ok(None);
    }
    let mut references_categories = false;
    source
        .legend_content_spec()
        .visit_native_refs(&mut |reference| {
            references_categories |= matches!(
                reference.kind(),
                LegendGroupKind::Entries | LegendGroupKind::Swatches
            ) && reference.channel_value().is_none_or(|channel| {
                crate::guides::reference::legend_channel_matches(
                    channel,
                    crate::scales::ScaleChannel::FillColor,
                )
            });
        });
    if references_categories {
        return Ok(None);
    }
    let role = panel
        .appearance
        .marks
        .get_fills()
        .get_bodies()
        .get_bar_body()
        .get_fill_alpha();
    Ok(Some(
        panel
            .appearance
            .position_accent(marks.uniform_fill_alpha(role)?)?,
    ))
}

pub(crate) fn resolved_colors(
    chart: &crate::builder::PlotDescription,
    axes: &crate::orchestrator::registration::PreparedAxesOwner,
    binding: &CategoricalBinding,
    theme: &crate::theme::ResolvedTheme,
    resources: &crate::font::canonical::OperationContext,
) -> Result<(std::sync::Arc<CategoryColors>, AccentColors), Error> {
    let colors = if chart.colors_by_sign() {
        binding.resolve(std::iter::empty(), theme, resources)?
    } else if let Some(categories) = binding.axis_categories(axes) {
        binding.resolve(categories.iter().map(String::as_str), theme, resources)?
    } else if binding.local_len() == 0 {
        let categories = axes
            .groups(usize::from(matches!(
                chart.kind(),
                crate::plots::PlotKind::HorizontalBar
                    | crate::plots::PlotKind::StackedHorizontalBar
            )))
            .expect("prepared Bar categories")
            .primary_levels();
        binding.resolve(categories.iter().map(String::as_str), theme, resources)?
    } else {
        binding.resolve(binding.values(), theme, resources)?
    };
    let accents = AccentColors::resolve(
        theme.marks.get_accents(),
        if chart.colors_by_sign() { 2 } else { 0 },
    )?;
    Ok((colors, accents))
}

pub(crate) const BAR_INSET_SEPARATOR_WIDTH: f32 = 0.8;

pub(crate) fn bar_uses_auxiliary_hatch(
    chart: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    colors: &CategoryColors,
) -> bool {
    colors.uses_auxiliary_cue()
        && crate::orchestrator::registration::bar_auxiliary_hatch_allowed(chart, theme)
}

pub(crate) fn bar_uses_inset_separator(
    chart: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    colors: &CategoryColors,
    use_hatch: bool,
) -> bool {
    let body = theme.marks.get_fills().get_bodies().get_bar_body();
    if body.origins.outline.is_none() || body.get_outline().is_some() {
        return false;
    }
    if use_hatch {
        return true;
    }
    mode(chart) == BarMode::Stacked && colors.len() >= 2
}

pub(crate) fn bar_fill_style(
    chart: &PlotDescription,
    theme: &crate::theme::ResolvedTheme,
    colors: &CategoryColors,
    rgb: (u8, u8, u8),
    slot: Option<usize>,
    backdrop: Option<crate::theme::OpaqueColor>,
) -> Result<FillStyle, Error> {
    let body = theme.marks.get_fills().get_bodies().get_bar_body();
    let mut style = body.backend_style(rgb);
    let use_hatch = bar_uses_auxiliary_hatch(chart, theme, colors);
    if use_hatch {
        if let Some(slot) = slot {
            style.hatch = CategoryColors::auxiliary_area_hatch(slot, style.color)?;
        }
    }
    if bar_uses_inset_separator(chart, theme, colors, use_hatch) {
        style.stroke =
            backdrop.map_or_else(|| crate::Color::rgb(255, 255, 255), crate::Color::from);
        style.stroke_width = BAR_INSET_SEPARATOR_WIDTH;
        style.stroke_inside = true;
    }
    Ok(style)
}

pub(crate) type BarColorSlot = ((u8, u8, u8), Option<usize>);

pub(crate) fn bar_color_and_slot(
    chart: &PlotDescription,
    categories: &[String],
    bar: &PreparedBar,
    colors: &CategoryColors,
    accents: &AccentColors,
) -> Result<BarColorSlot, Error> {
    if chart.colors_by_sign() {
        Ok((accents.color(usize::from(bar.end < bar.start))?, None))
    } else if let Some(hue) = &bar.hue_key {
        let token = hue.as_ref().value;
        Ok((colors.color(token)?, colors.index_of_token(token)))
    } else {
        let token = &categories[bar.category_index];
        Ok((colors.color(token)?, colors.index_of_token(token)))
    }
}

#[derive(Debug)]
pub(crate) struct BarShape {
    pub(crate) group: Option<crate::data::GroupKey>,
    pub(crate) observation: Option<(usize, Option<usize>)>,
    pub(crate) data_position: Option<crate::coordinates::DataPosition>,
    pub(crate) parts: projected::Parts,
    pub(crate) fill: FillStyle,
    pub(crate) interval_style: crate::render::backend::LineStyle,
}

#[derive(Debug)]
pub(crate) struct BarPointPayload {
    pub(crate) point: crate::render::backend::Point2D,
    pub(crate) style: PointStyle,
    pub(crate) layer_index: usize,
    pub(crate) row_index: usize,
}

#[derive(Debug)]
pub(crate) struct BarPayload {
    pub(crate) clip: crate::layout::PixelRect,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
    pub(crate) zero: Vec<[crate::render::backend::Point2D; 2]>,
    pub(crate) zero_style: crate::render::backend::LineStyle,
    pub(super) members: Vec<result::BarMembers>,
    pub(crate) bars: Vec<BarShape>,
    pub(crate) paint: projected::Paint,
    pub(crate) bar_labels: Vec<labels::BarLabelPayload>,
    pub(crate) text: Vec<(usize, crate::render::backend::PlacedText)>,
    pub(crate) points: Vec<BarPointPayload>,
}

/// Combine significance and mark clearances on each physical axis.
pub(crate) fn automatic_ink_expansions(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    prepared: &PreparedBars,
    payload: &BarPayload,
    projection: &crate::layout::Projection,
    scope: &crate::layout::fit::FitScope,
) -> Result<[Option<crate::layout::interior::DomainExpansion>; 2], crate::layout::fit::PlanError> {
    let horizontal = matches!(
        registered.source.kind(),
        crate::plots::PlotKind::HorizontalBar | crate::plots::PlotKind::StackedHorizontalBar
    );
    let group = usize::from(horizontal);
    let mut automatic = registered.raw_windows().map(|window| window.is_none());
    automatic[group] = registered.position_can_expand(group);
    if !automatic[0] && !automatic[1] {
        return Ok(payload.domain_expansions);
    }
    let mut ink = crate::render::geometry::GeometrySnapshot::new();

    for bar in &payload.bars {
        payload.paint.measure(&mut ink, bar, None)?;
    }

    for entry in &payload.points {
        ink.scatter_with_clip(std::slice::from_ref(&entry.point), &entry.style, None)?;
    }
    for label in &payload.bar_labels {
        ink.text(label.placed.placement, &label.placed.plan, None)?;
    }
    let Some(bounds) = ink
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    else {
        return Ok(payload.domain_expansions);
    };
    let mut numeric = prepared.value_range;

    for point in &prepared.points {
        numeric.0 = numeric.0.min(point.value);
        numeric.1 = numeric.1.max(point.value);
    }
    for label in &payload.bar_labels {
        numeric.0 = numeric.0.min(label.anchor_data);
        numeric.1 = numeric.1.max(label.anchor_data);
    }
    let mut source = [projection.x_range(), projection.y_range()];
    source[1 - group] = numeric;
    let proposals = crate::layout::interior::automatic_absolute_ink_expansions(
        source, projection, bounds, automatic, scope,
    )?;
    Ok(crate::layout::interior::merge_mark_domain_expansions(
        payload.domain_expansions,
        proposals,
    ))
}

impl BarPayload {
    fn draw_primary(&self, backend: &mut dyn crate::render::backend::Backend) -> Result<(), Error> {
        for line in &self.zero {
            with_mark_tag(
                backend,
                &PrimaryMarkTag::role(ElementRole::ReferenceLine),
                |b| b.draw_line(line, &self.zero_style),
            )?;
        }
        for (idx, bar) in self.bars.iter().enumerate() {
            let mut mark = PrimaryMarkTag::role(ElementRole::Bar).with_group(bar.group.clone());
            if let Some((slot, id)) = bar.observation {
                mark = mark.with_row(slot, id);
            } else {
                mark = mark.with_member(MemberKey::index([idx])?);
                if let Some(source) = self.members.get(idx) {
                    mark.member_rows.clone_from(&source.rows);
                    mark.source_members = Some(source.members.clone());
                }
            }
            mark.data_pos.clone_from(&bar.data_position);
            with_mark_tag(backend, &mark, |b| {
                self.paint.draw_body(b, &bar.parts, &bar.fill)
            })?;
            for &(role, ref line) in self.paint.intervals(&bar.parts) {
                mark.role = role;
                with_mark_tag(backend, &mark, |b| b.draw_line(line, &bar.interval_style))?;
            }
        }
        for label in &self.bar_labels {
            if !label.unclipped {
                labels::draw_bar_label(backend, label)?;
            }
        }
        for (index, text) in &self.text {
            PrimaryMarkTag::role(ElementRole::Significance)
                .with_member(MemberKey::index([*index])?)
                .draw_label(backend, text)?;
        }
        Ok(())
    }

    pub(crate) fn draw(
        &self,
        source: &PlotDescription,
        backend: &mut dyn crate::render::backend::Backend,
    ) -> Result<(), Error> {
        crate::render::backend::with_clip(backend, self.clip, |backend| {
            if source.primary_present_spec() {
                self.draw_primary(backend)?;
            }
            for entry in &self.points {
                let aux_tag = match source
                    .payload
                    .bar_point_layers
                    .get(entry.layer_index)
                    .zip(source.payload.bar_point_layer_slots.get(entry.layer_index))
                {
                    Some((layer, &slot)) => PrimaryMarkTag::auxiliary(
                        LayerSlot::Added(slot),
                        layer.identity.clone(),
                        ElementRole::Point,
                    )
                    .with_group(
                        layer
                            .series_values()
                            .and_then(|s| s.key_at(entry.row_index))
                            .map(crate::data::GroupKey::single),
                    ),
                    None => PrimaryMarkTag::chrome(),
                };
                let tag = aux_tag.with_row(entry.row_index, None);
                with_mark_tag(backend, &tag, |b| {
                    b.draw_scatter(std::slice::from_ref(&entry.point), &entry.style)
                })?;
            }
            Ok(())
        })?;
        if source.primary_present_spec() {
            for label in &self.bar_labels {
                if label.unclipped {
                    labels::draw_bar_label(backend, label)?;
                }
            }
        }
        Ok(())
    }

    fn measure_attached_text_ink(
        &mut self,
        projection: &crate::layout::Projection,

        registered: &crate::orchestrator::registration::PlotRegistration<'_>,
        prepared: &PreparedBars,
        categories: &[String],

        scope: &crate::layout::fit::FitScope,
    ) -> Result<(), crate::layout::fit::PlanError> {
        let clip = crate::render::backend::validate_clip_region(self.clip)?.panel();
        let horizontal = matches!(
            registered.source.kind(),
            crate::plots::PlotKind::HorizontalBar | crate::plots::PlotKind::StackedHorizontalBar
        );
        let automatic = if horizontal {
            registered.raw_windows()[0].is_none()
        } else {
            registered.raw_windows()[1].is_none()
        };
        if self.text.len() != prepared.significance.len() {
            return Err(Error::Render(
                "selected Bar annotation count differs from prepared targets".into(),
            )
            .into());
        }
        let mut full_text = crate::render::geometry::GeometrySnapshot::new();

        for (index, (_, text)) in self.text.iter().enumerate() {
            let mut ink = crate::render::geometry::GeometrySnapshot::new();
            ink.text(text.placement, &text.plan, None)?;
            for bounds in ink.bounds() {
                let categorical_overflow = if horizontal {
                    bounds.bottom < clip.y0 || bounds.top > clip.y1
                } else {
                    bounds.left < clip.x0 || bounds.right > clip.x1
                };
                let numeric_overflow = if horizontal {
                    bounds.left < clip.x0 || bounds.right > clip.x1
                } else {
                    bounds.bottom < clip.y0 || bounds.top > clip.y1
                };
                if categorical_overflow || (numeric_overflow && !automatic) {
                    return Err(scope
                        .child(crate::layout::AddressRole::Annotation, index)?
                        .failure(
                            crate::layout::fit::FitKind::OverlayCollision,
                            "required Bar annotation ink exceeds its assigned plot panel",
                        )
                        .into());
                }
            }
            full_text.append(&ink)?;
        }
        if automatic {
            if let Some(bounds) = full_text
                .bounds()
                .iter()
                .copied()
                .reduce(crate::render::geometry::GeometryBox::union)
            {
                let first = prepared.significance.first().ok_or_else(|| {
                    Error::Render("Bar annotation ink has no prepared target".into())
                })?;
                let mut extrema = (first.edge, first.edge);
                for target in &prepared.significance {
                    extrema.0 = extrema.0.min(target.edge);
                    extrema.1 = extrema.1.max(target.edge);
                }
                let category_range = (0.0, categories.len() as f64);
                let source = if horizontal {
                    [extrema, category_range]
                } else {
                    [category_range, extrema]
                };
                let requests = crate::layout::interior::automatic_absolute_ink_expansions(
                    source,
                    projection,
                    bounds,
                    if horizontal {
                        [true, false]
                    } else {
                        [false, true]
                    },
                    scope,
                )?;
                self.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
                    self.domain_expansions,
                    requests,
                );
            }
        }
        Ok(())
    }

    pub(crate) fn retain(
        mut self,
        layout: &crate::layout::Layout,
        significance: crate::significance::SignificancePlan,
        deferred_annotation_text: Vec<crate::layout::DeferredAnnotationTextPlan>,
        context: &crate::spec::PlotMeasureContext<'_, '_>,
        chart: &PlotDescription,
        prepared: &PreparedBars,
    ) -> Result<crate::layout::interior::MeasuredCoordinateMarks, crate::layout::fit::PlanError>
    {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        let clip = crate::render::backend::validate_clip_region(self.clip)?.panel();
        self.measure_attached_text_ink(
            &layout.projection,
            context.registered,
            prepared,
            &context
                .registered
                .axes
                .groups(usize::from(matches!(
                    chart.kind(),
                    crate::plots::PlotKind::HorizontalBar
                        | crate::plots::PlotKind::StackedHorizontalBar
                )))
                .expect("prepared Bar categories")
                .raw,
            context.fit_scope(),
        )?;
        for line in &self.zero {
            geometry.line(line, &self.zero_style, Some(clip))?;
        }
        for bar in &self.bars {
            self.paint.measure(&mut geometry, bar, Some(clip))?;
        }
        for label in &self.bar_labels {
            geometry.text(
                label.placed.placement,
                &label.placed.plan,
                (!label.unclipped).then_some(clip),
            )?;
        }
        for (_, text) in &self.text {
            geometry.text(text.placement, &text.plan, Some(clip))?;
        }
        for entry in &self.points {
            geometry.scatter(std::slice::from_ref(&entry.point), &entry.style, clip)?;
        }
        for bracket in significance.inside_brackets() {
            geometry.bracket(crate::render::backend::PlannedSignificanceCall {
                capture: None,
                bracket: &bracket.geometry,
                style: &bracket.style,
                label: &bracket.label,
            })?;
        }
        let mut result = crate::layout::interior::MeasuredCoordinateMarks::new(
            crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
                payload: crate::layout::interior::MarkPayload::Bars(self),
                geometry,
            })?,
        );
        result.significance = Some(significance);
        result.deferred_annotation_text = deferred_annotation_text;
        Ok(result)
    }
}

fn numeric_axis_coordinate(
    chart: &PlotDescription,
    values: &crate::NumericValues,
    logical: usize,
    row: usize,
) -> Option<crate::coordinates::DataCoordinate> {
    let value = values.get(row).flatten()?;
    let physical = chart.payload.axis_order.pair([0, 1])[logical];
    let unit = values.get_unit().or_else(|| chart.source_unit(physical));
    let target = chart.estimate_unit(logical);
    let displayed = match (unit, target) {
        (Some(from), Some(to)) if !from.same_representation(to) => from
            .converter_in(to, chart.axis_equivalency(physical))
            .ok()?
            .convert(value)
            .ok()?,
        _ => value,
    };
    crate::coordinates::DataCoordinate::numeric(crate::coordinates::NumericCoordinate(
        displayed,
        target.or(unit).cloned(),
    ))
    .ok()
}

fn native_position_coordinate(
    chart: &PlotDescription,
    positions: &AxisValues,
    logical: usize,
    row: usize,
) -> Option<crate::coordinates::DataCoordinate> {
    match positions {
        AxisValues::Numeric(values) => numeric_axis_coordinate(chart, values, logical, row),
        AxisValues::Date(values) => Some(crate::coordinates::DataCoordinate::date(
            values.get(row).flatten()?,
        )),
        AxisValues::Instant(values) => Some(crate::coordinates::DataCoordinate::instant(
            values.get(row).flatten()?.clone(),
        )),
        AxisValues::Duration(values) => Some(crate::coordinates::DataCoordinate::duration(
            values.get(row).flatten()?,
        )),
        AxisValues::Category(_) | AxisValues::Keys(_) => None,
    }
}

fn temporal_span_end(
    values: &AxisValues,
    row: usize,
) -> Option<crate::coordinates::DataCoordinate> {
    match values {
        AxisValues::Date(values) => Some(crate::coordinates::DataCoordinate::date(
            values.get(row).flatten()?,
        )),
        AxisValues::Instant(values) => Some(crate::coordinates::DataCoordinate::instant(
            values.get(row).flatten()?.clone(),
        )),
        AxisValues::Duration(values) => Some(crate::coordinates::DataCoordinate::duration(
            values.get(row).flatten()?,
        )),
        _ => None,
    }
}

fn temporal_height_end(
    input: &BarInput,
    bar: &PreparedBar,
    row: usize,
) -> Option<crate::coordinates::DataCoordinate> {
    let values = input.heights_values()?;
    let AxisValues::Duration(durations) = values else {
        return None;
    };
    let height = durations.get(row).flatten()?.nanoseconds();
    let day_ns: i128 = 86_400_000_000_000;
    let coordinate = match bar.baseline? {
        extent::ResolvedBaseline::Instant { raw, .. } => {
            let end = raw.checked_add(height)?;
            crate::coordinates::DataCoordinate::instant(
                crate::data::Timestamp::from_unix_ns(end).ok()?,
            )
        }
        extent::ResolvedBaseline::Duration { raw, .. } => {
            let end = raw.checked_add(height)?;
            crate::coordinates::DataCoordinate::duration(crate::data::Duration::from_nanos(end))
        }
        extent::ResolvedBaseline::Date { raw, .. } => {
            if height % day_ns != 0 {
                return None;
            }
            let end = raw.checked_add(height / day_ns)?;
            let days = i64::try_from(end).ok()?;
            crate::coordinates::DataCoordinate::date(
                crate::data::Date::from_days_since_epoch(days).ok()?,
            )
        }
        extent::ResolvedBaseline::Numeric { .. } => return None,
    };
    Some(coordinate)
}

/// Resolve the scientific category/position coordinate for one prepared bar entity.
///
/// Native-scale bars reuse their exact original numeric or temporal position coordinate.
/// Categorical bars report their exact original [`crate::data::RawKey`] (or
/// `(category, series)` key pair via `DataCoordinate::key_series` for grouped/dodged
/// bars), never falling back to local slot ordinals.
pub(crate) fn bar_category_coordinate(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    groups: Option<&crate::orchestrator::registration::PreparedCategorySource>,
    bar: &PreparedBar,
) -> Option<crate::coordinates::DataCoordinate> {
    if let Some((positions, category_logical)) = chart.native_positions() {
        let row = data.row_index(bar.first_row?);
        return native_position_coordinate(chart, positions, category_logical, row);
    }
    let cat_key = groups?.keys.get(bar.category_index)?.clone();
    if mode(chart) == BarMode::Grouped {
        if let Some(hue) = &bar.hue_key {
            return Some(crate::coordinates::DataCoordinate::key_series(
                cat_key,
                hue.raw_key().clone(),
            ));
        }
    }
    Some(crate::coordinates::DataCoordinate::key(cat_key))
}

/// The picked scientific position of one prepared bar entity.
pub(crate) fn bar_pick_data_position(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    bar: &PreparedBar,
    entity_end: f64,
) -> Option<crate::coordinates::DataPosition> {
    let (positions, category_logical) = chart.native_positions()?;
    let input = chart.bar_input()?;
    let row = data.row_index(bar.first_row?);
    let category = native_position_coordinate(chart, positions, category_logical, row)?;
    let value_logical = 1 - category_logical;
    let value = match &input.source {
        BarSource::Spans { end, .. } if end.temporal_kind().is_some() => {
            temporal_span_end(end, row)?
        }
        BarSource::Heights { values, .. } if values.temporal_kind().is_some() => {
            temporal_height_end(input, bar, row)?
        }
        _ => {
            let unit = chart
                .estimate_unit(value_logical)
                .cloned()
                .or_else(|| chart.source_unit(value_logical).cloned());
            crate::coordinates::DataCoordinate::numeric(crate::coordinates::NumericCoordinate(
                entity_end, unit,
            ))
            .ok()?
        }
    };
    let logical = if category_logical == 0 {
        [category, value]
    } else {
        [value, category]
    };
    let [x, y] = chart.payload.axis_order.pair(logical);
    Some(crate::coordinates::DataPosition::new(x, y))
}

pub(crate) fn mode(chart: &crate::builder::PlotDescription) -> BarMode {
    if matches!(
        chart.kind(),
        crate::plots::PlotKind::StackedBar | crate::plots::PlotKind::StackedHorizontalBar
    ) {
        BarMode::Stacked
    } else if chart.group_col().is_some() {
        BarMode::Grouped
    } else {
        BarMode::Single
    }
}

pub(crate) fn retained(
    family: Option<crate::orchestrator::registration::FamilyRef<'_>>,
) -> Result<&PreparedBars, Error> {
    family
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Bars { marks, .. } => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("bar measurement requires root-prepared semantics".into()))
}

pub(crate) fn domain_expansion(
    range: (f64, f64),
    marks: (f64, f64),
    brackets: (f64, f64),
    axis: crate::layout::interior::ClearanceAxis,
) -> Result<Option<crate::layout::interior::DomainExpansion>, Error> {
    let limits = (marks.0.min(brackets.0), marks.1.max(brackets.1));
    if limits == range {
        return Ok(None);
    }
    // Bracket bisection gives the minimum for this projection's pixel clearances.
    // Reuse the bar's anchored automatic padding so reprojected attached marks
    // do not chase that boundary asymptotically across parent feedback rounds.
    let expanded = crate::layout::anchored_auto_range(limits, None, 0.0)?;
    Ok(Some(crate::layout::interior::DomainExpansion {
        axis,
        limits: (range.0.min(expanded.0), range.1.max(expanded.1)),
    }))
}

pub(crate) fn attached_significance_text_plans(
    context: &crate::spec::PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    marks: &[PreparedBarSignificance],
    appearance: &crate::theme::TextTheme,
    alignment: impl Fn(&PreparedBarSignificance) -> crate::layout::PhysicalTextAlignment,
    owner: &str,
    exact_override: bool,
) -> Result<Vec<crate::layout::ResolvedTextPlan>, Error> {
    let eligible =
        crate::data::source::collect_source(marks.iter().map(|mark| Ok(mark.source_index)))?;
    let mut plans = crate::data::source::collect_source(marks.iter().map(|mark| {
        crate::layout::fit::measured(crate::layout::text::request::measure_occurrence(
            request,
            &mark.label,
            crate::text::TextAppearance {
                theme: appearance,
                exact_override,
                layout: request.text_layouts.significance.as_ref(),
            },
            i64::MAX,
            alignment(mark),
            owner,
            context.fit_scope(),
            (mark.source_index, &eligible),
        ))
        .map_err(crate::layout::fit::PlanError::into_error)
    }))?;
    crate::layout::text::font_fit::uniform(request, &mut plans, context.fit_scope())
        .map_err(crate::layout::fit::PlanError::into_error)?;
    Ok(plans)
}

/// Maximum rendered value at each comparison target, including the overhang
/// of supplemental points and attached labels along the response axis.
pub(crate) fn comparison_maxima(
    prepared: &PreparedBars,
    count: usize,
    mode: BarMode,
    value_per_pixel: f64,
    attached: &BarSignificance,
    attached_label_plans: &[crate::layout::ResolvedTextPlan],
    horizontal: bool,
) -> Result<Vec<Vec<f64>>, Error> {
    let anchor_count = prepared.series.len().max(1);
    let mut rendered_maxima = crate::data::source::collect_source((0..count).map(|_| {
        crate::data::source::collect_source((0..anchor_count).map(|_| Ok(f64::NEG_INFINITY)))
    }))?;
    for bar in &prepared.bars {
        let anchor = bar.series_index.unwrap_or(0);
        rendered_maxima[bar.category_index][anchor] = rendered_maxima[bar.category_index][anchor]
            .max(
                bar.drawn_interval()
                    .map_or(bar.start.max(bar.end), |(_, upper)| bar.start.max(upper)),
            );
    }
    for point in &prepared.points {
        let clearance = point.value + f64::from(point.style.radius) * value_per_pixel;
        rendered_maxima[point.category_index][point.series_index.unwrap_or(0)] =
            rendered_maxima[point.category_index][point.series_index.unwrap_or(0)].max(clearance);
    }
    for (mark, text_plan) in prepared
        .significance
        .iter()
        .zip(attached_label_plans)
        .filter(|(mark, _)| mark.positive)
    {
        let width = if horizontal {
            text_plan.width()
        } else {
            text_plan.height()
        };
        let clearance = mark.edge + attached.appearance.attached_reserve(width)? * value_per_pixel;
        if let Some(series_index) = mark.series_index {
            rendered_maxima[mark.category_index][series_index] =
                rendered_maxima[mark.category_index][series_index].max(clearance);
        } else {
            for maximum in &mut rendered_maxima[mark.category_index] {
                if maximum.is_finite() {
                    *maximum = maximum.max(clearance);
                }
            }
        }
    }
    if mode != BarMode::Grouped {
        for maxima in &mut rendered_maxima {
            let maximum = maxima.iter().copied().fold(0.0_f64, f64::max);
            maxima.fill(maximum);
        }
    }
    Ok(rendered_maxima)
}

pub(crate) fn validate_attached_text(
    marks: &[PreparedBarSignificance],
    plans: &mut [crate::layout::ResolvedTextPlan],
    panel: crate::layout::PixelRect,
    scope: &crate::layout::fit::FitScope,
    vertical: bool,
    pending_domain: bool,
    place: impl Fn(
        &PreparedBarSignificance,
        &crate::layout::ResolvedTextPlan,
    ) -> Result<crate::render::backend::PlacedText, Error>,
) -> Result<(), crate::layout::fit::PlanError> {
    let mut text = crate::data::source::collect_source(
        marks
            .iter()
            .zip(plans.iter())
            .map(|(mark, plan)| place(mark, plan)),
    )?;
    let indices =
        crate::data::source::collect_source(marks.iter().map(|mark| Ok(mark.source_index)))?;
    crate::layout::text::visibility::apply(&mut text, &indices, panel, vertical, scope)?;
    for (index, label) in text.iter_mut().enumerate() {
        if !pending_domain {
            label.plan = crate::layout::text::placement::contain(
                label.plan.clone(),
                label.placement,
                panel,
                &scope.child(crate::layout::AddressRole::Annotation, indices[index])?,
            )?;
        }
    }
    crate::layout::text::visibility::require_nonoverlap(&mut text, scope)?;
    for (plan, text) in plans.iter_mut().zip(text) {
        *plan = text.plan;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct BarSummaryInput<'a> {
    callback_rows: Option<&'a SampleRows>,
    capture: bool,
    units: Option<&'a [Vec<u8>]>,
    input: &'a BarInput,
    facet_identity: &'a FacetIdentity,
    dimensions: &'a [(GroupDimension, RawKey)],
    category: &'a crate::CategoryValues,
    series: Option<&'a crate::CategoryValues>,
}

struct SingleBarCell<'a> {
    first_row: usize,
    slots: Vec<usize>,
    category_index: usize,
    hue_key: Option<CategoryKey>,
    values: Vec<f64>,
    units: Vec<&'a [u8]>,
}

struct GroupedBarCell<'a> {
    first_row: usize,
    slots: Vec<usize>,
    category_index: usize,
    series_index: usize,
    hue_key: Option<CategoryKey>,
    values: Vec<f64>,
    units: Vec<&'a [u8]>,
}

/// Build prepared bar data from category, value, and optional series channels.
pub(crate) fn prepare(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    mode: BarMode,
    theme: &crate::Theme,
    numeric: Option<crate::numeric::source::NumericBinding<'_>>,
) -> Result<(PreparedBars, Vec<String>, Vec<String>), Error> {
    prepare_scoped(
        chart,
        data,
        mode,
        theme,
        None,
        chart.significance_annotations(),
        numeric,
    )
}

pub(crate) fn prepare_scoped<'a>(
    chart: &crate::builder::PlotDescription,
    data: PlotData<'_, '_>,
    mode: BarMode,
    theme: &crate::Theme,
    facet: Option<crate::data::FacetAxisSources<'_>>,
    annotations: impl IntoIterator<Item = &'a crate::significance::SignificanceAnnotation>,
    numeric: Option<crate::numeric::source::NumericBinding<'_>>,
) -> Result<(PreparedBars, Vec<String>, Vec<String>), Error> {
    let (mut prepared, categories, series, hues) = prepare_core(chart, data, mode, facet, numeric)?;
    let crate::data::DataColumn::Category(category) = data.column(
        chart
            .x_col()
            .ok_or_else(|| Error::Data("bar category column is missing".into()))?,
    )?
    else {
        unreachable!("prepared bar category")
    };
    let series_values = chart.legend_group_values();
    let mut fields = Vec::new();
    crate::data::source::reserve_source(&mut fields, 2)?;
    fields.push(category.original_field());
    fields.extend(series_values.map(crate::CategoryValues::original_field));
    let fill_alpha = chart.prepare_scoped_alpha(
        AlphaTarget::Fill,
        AlphaUnitKind::Aggregate,
        &fields,
        data.facet_selector()?,
    )?;
    let line_alpha = if mode == BarMode::Stacked {
        None
    } else {
        Some(chart.prepare_scoped_alpha(
            AlphaTarget::Line,
            AlphaUnitKind::Aggregate,
            &fields,
            data.facet_selector()?,
        )?)
    };
    for bar in &mut prepared.bars {
        let key = (category, categories[bar.category_index].as_str());
        let series = series_values.zip(bar.series_index.map(|index| series[index].as_str()));
        bar.fill_alpha = fill_alpha.aggregate(key, series)?;
        if let Some(alpha) = line_alpha
            .as_ref()
            .filter(|_| bar.drawn_interval().is_some())
        {
            bar.line_alpha = alpha.aggregate(key, series)?;
        }
    }
    apply_attached_significance(
        chart,
        annotations,
        &mut prepared,
        &categories,
        &series,
        mode,
    )?;
    prepared.points =
        prepare_point_layers(chart, data, &prepared, mode, &categories, &series, theme)?;
    for point in &prepared.points {
        prepared.value_range.0 = prepared.value_range.0.min(point.value);
        prepared.value_range.1 = prepared.value_range.1.max(point.value);
    }
    let keys = if hues.is_empty() { &categories } else { &hues };
    chart.validate_categorical_colors(keys.iter().map(String::as_str))?;
    prepared.series = series;
    Ok((prepared, categories, hues))
}

fn copy_level_order(levels: &[String]) -> crate::Result<Vec<String>> {
    crate::data::source::collect_source(
        levels
            .iter()
            .map(|s| crate::data::source::copy_source_string(s)),
    )
}

#[expect(
    clippy::type_complexity,
    reason = "original build outputs move directly into their axis and policy owners without a retained wrapper"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one bar preparation pass builds direct, aggregated, stacked and matrix entities"
)]
fn prepare_core(
    chart: &crate::builder::PlotDescription,
    data: PlotData<'_, '_>,
    mode: BarMode,
    facet: Option<crate::data::FacetAxisSources<'_>>,
    numeric: Option<crate::numeric::source::NumericBinding<'_>>,
) -> Result<(PreparedBars, Vec<String>, Vec<String>, Vec<String>), Error> {
    data.validate_row_source()?;
    let x_col = chart
        .x_col()
        .ok_or_else(|| Error::Data("bar: x column not set".into()))?;
    let y_col = chart
        .y_col()
        .ok_or_else(|| Error::Data("bar: y column not set".into()))?;

    let categories = crate::data::strict_strings(data, x_col, "bar")?;
    let direct = chart
        .bar_input()
        .is_some_and(|input| input.is_direct_records() || input.matrix().is_some());
    let counts = chart.bar_input().is_some_and(BarInput::is_counts);
    if let Some(matrix) = chart.bar_input().and_then(crate::spec::BarInput::matrix) {
        matrix
            .categories
            .validate_unique_keys("categories (category)")?;
        matrix.series.validate_unique_keys("series_keys (series)")?;
    }
    let values = if direct || counts {
        Vec::new()
    } else {
        crate::data::strict_finite_f64(data, y_col, "bar")?
    };
    let sample_range = if direct || counts {
        None
    } else {
        sample_range(chart, data, mode, &values)?
    };

    let channels = crate::data::collective_channels(
        data,
        chart.group_col(),
        chart.hue_col(),
        Some(&categories),
        "bar",
    )?;
    let group_order = copy_level_order(
        facet
            .and_then(|f| f.groups)
            .unwrap_or(&channels.group_levels),
    )?;
    let hue_order = copy_level_order(facet.and_then(|f| f.hues).unwrap_or(&channels.hue_levels))?;
    let hues = chart.legend_hue_values().zip(channels.hues.as_deref());
    let units = chart
        .bar_units_col()
        .map(|column| sampling_unit_keys(data, column))
        .transpose()?;
    let crate::data::DataColumn::Category(category) = data.column(x_col)? else {
        return Err(Error::Data(
            "bar: category column is not categorical".into(),
        ));
    };
    let (facet_identity, dimensions) = facet_identity(chart, data)?;
    let callback_rows = callback_rows(chart, data)?;
    let operation = data.source_resources();
    let capture = operation.captures_results()
        || (operation.pick_collector.is_some() && reduces_rows(chart))
        || extent::needs_source_members(chart)
        || chart.bar_labels_spec().is_some();
    let summary = || -> Result<_, Error> {
        Ok(BarSummaryInput {
            callback_rows: callback_rows.as_ref(),
            capture,
            units: units.as_deref(),
            input: chart
                .bar_input()
                .ok_or_else(|| Error::Data("ordinary bar input is not configured".into()))?,
            facet_identity: &facet_identity,
            dimensions: &dimensions,
            category,
            series: chart.legend_group_values(),
        })
    };
    let (bars, mut categories, series, hues) = if direct {
        prepare_direct(
            chart,
            data,
            mode,
            &categories,
            channels.groups.as_deref(),
            hues,
            group_order,
            hue_order,
            &facet_identity,
            capture,
        )?
    } else if counts {
        prepare_counts(
            data,
            categories,
            channels.groups,
            hues,
            group_order,
            hue_order,
            summary()?,
        )?
    } else {
        match mode {
            BarMode::Single => prepare_single(categories, hues, values, hue_order, summary()?),
            BarMode::Grouped => {
                let groups = channels
                    .groups
                    .ok_or_else(|| Error::Data("clustered bar requires a series column".into()))?;
                prepare_grouped(
                    categories,
                    groups,
                    hues,
                    values,
                    group_order,
                    hue_order,
                    summary()?,
                )
            }
            BarMode::Stacked => {
                let groups = channels
                    .groups
                    .ok_or_else(|| Error::Data("stacked bar requires a series column".into()))?;
                prepare_stacked(
                    chart,
                    categories,
                    groups,
                    hues,
                    values,
                    (group_order, hue_order),
                    capture,
                )
            }
        }?
    };
    let mut prepared = PreparedBars::new(bars, sample_range)?;
    apply_category_order(
        &mut prepared,
        &mut categories,
        chart.category_order_spec(),
        mode,
        !data.is_full_plot(),
    )?;
    let series_column = chart.legend_group_values();
    extent::resolve(
        &extent::ExtentContext {
            chart,
            data,
            categories: &categories,
            series: &series,
            category_column: category,
            series_column,
            facet_identity: &facet_identity,
        },
        &mut prepared,
    )?;
    prepared.convert_estimates(chart, data, mode)?;
    if !direct {
        if let Some(bounds) = chart.bar_bound_cols() {
            apply_precomputed_bounds(chart, data, &mut prepared, &categories, &series, bounds)?;
        }
    }
    select_intervals(chart, data, &mut prepared)?;
    prepared.bar_labels = labels::prepare(
        chart,
        data,
        &prepared,
        &categories,
        &series,
        category,
        series_column,
        &facet_identity,
        numeric,
    )?;
    Ok((prepared, categories, series, hues))
}

fn select_intervals(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    prepared: &mut PreparedBars,
) -> crate::Result<()> {
    let plan = chart.arm_plan()?;
    for bar in &mut prepared.bars {
        if let (Some(row), Some(bounds)) = (bar.first_row, bar.interval) {
            bar.draw_interval = plan.shows(data.row_index(row), bar.end, bounds);
        }
    }
    if plan.drawn_domain {
        prepared.value_range = value_range(&prepared.bars)?;
    }
    Ok(())
}

fn callback_rows(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
) -> Result<Option<SampleRows>, Error> {
    use crate::data::source::collect_source;
    let Some(input) = chart.bar_input() else {
        return Ok(None);
    };
    if input.weights().is_none()
        && !matches!(input.statistic(), Some(Summary::Function(_)))
        && !input
            .error_bar()
            .is_some_and(|p| matches!(p.kind(), ErrorBarKind::Function(_)))
    {
        return Ok(None);
    }
    if input.custom_summary()
        && input.error_bar().is_some_and(|policy| {
            matches!(
                policy.kind(),
                ErrorBarKind::StandardDeviation(_) | ErrorBarKind::PercentileInterval(_)
            )
        })
    {
        // These policies use the observations directly, unlike the bootstrap
        // which returns draws in the estimator's own coordinates.
        let side = chart.payload.axis_order.pair([0, 1])[measurements::value_axis(chart)];
        if let Some(unit) = input
            .numeric_values()
            .and_then(crate::NumericValues::get_unit)
        {
            if !chart
                .source_unit(side)
                .is_some_and(|output| unit.accepts_declaration(output))
            {
                return Err(stat_error(
                    "bar: observation intervals require a custom estimate declared in the sample unit",
                ));
            }
        }
    }
    let mut slots = collect_source((0..data.height()).map(|row| Ok(data.row_index(row))))?;
    let ids = chart
        .source_row_map()
        .map(|rows| {
            collect_source(slots.iter().map(|&slot| {
                rows.get(slot)
                    .ok_or_else(|| stat_error("source row IDs do not align with the sample"))
            }))
        })
        .transpose()?;
    let units = chart
        .bar_units_col()
        .map(|column| {
            let crate::data::DataColumn::Category(values) = data.column(column)? else {
                return Err(stat_error("bar sampling units must be categorical"));
            };
            collect_source(slots.iter().map(|&slot| {
                values
                    .key_at(slot)
                    .ok_or_else(|| stat_error("missing sampling unit"))
            }))
        })
        .transpose()?;
    let weights = input.weights().map(|w| w.select(&slots)).transpose()?;
    // The captured columns above are panel-local. Expose the aligned parent
    // slots to the callback after looking up each local value and ID.
    for slot in &mut slots {
        crate::operation::check()?;
        *slot = chart.observation_slot(*slot);
    }
    Ok(Some(SampleRows {
        weights,
        slots,
        ids,
        units,
    }))
}

fn sampling_unit_keys(data: PlotData<'_, '_>, column: &str) -> Result<Vec<Vec<u8>>, Error> {
    // Use the existing row validation and diagnostic contract.
    crate::data::strict_strings(data, column, "bar sampling units")?;
    let crate::data::DataColumn::Category(values) = data.column(column)? else {
        return Err(Error::Data("bar sampling units must be categorical".into()));
    };
    crate::data::source::collect_source((0..data.height()).map(|row| {
        let key = values
            .key_at(data.row_index(row))
            .ok_or_else(|| Error::Data("bar sampling unit has no original key".into()))?;
        crate::data::key_bytes(&key)
    }))
}

fn facet_identity(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
) -> Result<(FacetIdentity, Vec<(GroupDimension, RawKey)>), Error> {
    let (row, column, wrap, _) = chart.facet_columns();
    let mut identity = Vec::new();
    let mut dimensions = Vec::new();
    for (facet_column, role) in [
        (row, GroupDimension::FacetRow),
        (column, GroupDimension::FacetColumn),
        (wrap, GroupDimension::FacetColumn),
    ] {
        let Some(facet_column) = facet_column else {
            continue;
        };
        let values = crate::data::strict_strings(data, facet_column, "bar facet identity")?;
        let level = values
            .first()
            .ok_or_else(|| Error::Data("bar facet cell contains no observations".into()))?;

        if values.iter().any(|value| value != level) {
            return Err(Error::Data(
                "bar facet preparation mixed multiple levels in one panel".into(),
            ));
        }
        let crate::data::DataColumn::Category(source) = data.column(facet_column)? else {
            return Err(Error::Data("bar facet column is not categorical".into()));
        };
        let key = source
            .key_for_level(level)
            .ok_or_else(|| Error::Data("bar facet level has no original key".into()))?;
        crate::data::source::reserve_source(&mut identity, 1)?;
        identity.push((source.original_field(), key.clone()));
        crate::data::source::reserve_source(&mut dimensions, 1)?;
        dimensions.push((role, key));
    }
    Ok((FacetIdentity(identity), dimensions))
}

fn apply_attached_significance<'a>(
    chart: &crate::builder::PlotDescription,
    annotations: impl IntoIterator<Item = &'a crate::significance::SignificanceAnnotation>,
    prepared: &mut PreparedBars,
    categories: &[String],
    series_order: &[String],
    mode: BarMode,
) -> Result<(), Error> {
    let category_keys = crate::significance::category_keys(
        chart,
        !matches!(
            chart.kind(),
            crate::spec::PlotKind::HorizontalBar | crate::spec::PlotKind::StackedHorizontalBar
        ),
        categories,
    )?;
    let series_keys = crate::significance::series_keys(chart, series_order)?;
    for (source_index, annotation) in annotations.into_iter().enumerate() {
        let Some(target) = annotation.at_target() else {
            continue;
        };

        let category_index = category_keys
            .iter()
            .position(|category| category == target.get_category())
            .ok_or_else(|| {
                Error::Data(
                    format!(
                    "bar significance references unknown category {:?}; available categories: {}",
                    target.get_category(),
                    categories.join(", ")
                )
                    .into(),
                )
            })?;
        let series_index = target
            .get_series()
            .map(|series| {
                series_keys
                    .iter()
                    .position(|candidate| candidate == series)
                    .ok_or_else(|| {
                        Error::Data(format!(
                            "bar significance references unknown series {series:?}; available series: {}",
                            series_order.join(", ")
                        ).into())
                    })
            })
            .transpose()?;
        if target.get_series().is_some() && mode == BarMode::Single {
            return Err(Error::Data(
                "series-qualified significance target requires a configured bar series".into(),
            ));
        }
        if prepared
            .significance
            .iter()
            .any(|mark| mark.category_index == category_index && mark.series_index == series_index)
        {
            return Err(Error::Data(
                format!(
                    "bar significance target {:?} is annotated more than once",
                    target.get_category()
                )
                .into(),
            ));
        }
        let bars = prepared.bars.iter().filter(|bar| {
            bar.category_index == category_index
                && series_index.is_none_or(|index| bar.series_index == Some(index))
        });
        let mut positive_edge = None::<f64>;
        let mut negative_edge = None::<f64>;
        for bar in bars {
            if bar.end >= bar.start {
                let edge = bar
                    .drawn_interval()
                    .map_or(bar.end, |(_, upper)| upper.max(bar.end));
                positive_edge = Some(positive_edge.map_or(edge, |current| current.max(edge)));
            } else {
                let edge = bar
                    .drawn_interval()
                    .map_or(bar.end, |(lower, _)| lower.min(bar.end));
                negative_edge = Some(negative_edge.map_or(edge, |current| current.min(edge)));
            }
        }
        let (edge, positive) = positive_edge
            .map(|edge| (edge, true))
            .or_else(|| negative_edge.map(|edge| (edge, false)))
            .ok_or_else(|| Error::Data("bar significance target has no rendered bar".into()))?;
        crate::data::source::reserve_source(&mut prepared.significance, 1)?;
        prepared.significance.push(PreparedBarSignificance {
            source_index,
            category_index,
            series_index,
            edge,
            positive,
            label: crate::data::source::copy_source_string(annotation.mark().glyph()?)?,
        });
    }
    Ok(())
}

/// Both preflight and prepared cells compare finite positions in one unit.
fn validate_endpoints(
    input: &BarInput,
    row: usize,
    value: f64,
    lower: f64,
    upper: f64,
) -> crate::Result<()> {
    if input.has_independent_intervals() {
        if lower > upper {
            return Err(Error::Data(
                format!(
                    "bar interval row {row} requires finite lower <= upper; got {lower} > {upper}"
                )
                .into(),
            ));
        }
    } else if lower > value || value > upper {
        return Err(Error::Data(format!(
            "bar estimate bounds row {row} requires finite lower <= value <= upper; got {lower} <= {value} <= {upper}"
        ).into()));
    }
    Ok(())
}

fn apply_precomputed_bounds(
    chart: &crate::builder::PlotDescription,
    data: crate::data::PlotData<'_, '_>,
    prepared: &mut PreparedBars,
    category_order: &[String],
    series_order: &[String],
    (lower_column, upper_column): (&str, &str),
) -> Result<(), Error> {
    let category_column = chart
        .x_col()
        .ok_or_else(|| Error::Data("bar: x column not set".into()))?;
    let input = chart.bar_input().expect("bounds require ordinary bars");
    let categories = crate::data::strict_strings(data, category_column, "bar estimate bounds")?;
    let groups = chart
        .group_col()
        .map(|column| crate::data::strict_strings(data, column, "bar estimate bounds"))
        .transpose()?;
    let lower = crate::data::strict_finite_f64(data, lower_column, "bar estimate bounds")?;
    let upper = crate::data::strict_finite_f64(data, upper_column, "bar estimate bounds")?;
    if lower.len() != categories.len() || upper.len() != categories.len() {
        return Err(Error::Data(
            "bar estimate bounds: category/lower/upper length mismatch".into(),
        ));
    }
    for row in 0..categories.len() {
        let category_index = category_order
            .iter()
            .position(|category| category == &categories[row])
            .ok_or_else(|| {
                Error::Data("bar estimate bounds category disappeared during preparation".into())
            })?;
        let series_index = groups
            .as_ref()
            .map(|values| {
                series_order
                    .iter()
                    .position(|group| group == &values[row])
                    .ok_or_else(|| {
                        Error::Data(
                            "bar estimate bounds series disappeared during preparation".into(),
                        )
                    })
            })
            .transpose()?;
        let bar = prepared
            .bars
            .iter_mut()
            .find(|bar| bar.category_index == category_index && bar.series_index == series_index)
            .ok_or_else(|| {
                Error::Data("bar estimate bounds cell disappeared during preparation".into())
            })?;
        validate_endpoints(input, row, bar.end, lower[row], upper[row])?;
        bar.interval = Some((lower[row], upper[row]));
    }

    prepared.value_range = value_range(&prepared.bars)?;
    Ok(())
}

fn index_keys(keys: &[RawKey]) -> Result<std::collections::HashMap<RawKey, usize>, Error> {
    let mut index = std::collections::HashMap::new();
    index
        .try_reserve(keys.len())
        .map_err(|e| Error::Data(format!("point layer key index: {e}").into()))?;
    for (slot, key) in keys.iter().enumerate() {
        crate::operation::check()?;
        index.entry(key.clone()).or_insert(slot);
    }
    Ok(index)
}

fn prepare_point_layers(
    source: &crate::builder::PlotDescription,
    data: PlotData<'_, '_>,
    prepared: &PreparedBars,
    mode: BarMode,
    categories: &[String],
    series_order: &[String],
    theme: &crate::Theme,
) -> Result<Vec<PreparedBarPoint>, Error> {
    if source.bar_point_layers().is_empty() {
        return Ok(Vec::new());
    }
    if mode == BarMode::Stacked {
        return Err(Error::Data(
            "bar point layers are not supported by stacked bars".into(),
        ));
    }
    let has_series = source.group_col().is_some();
    let category_keys = crate::significance::category_keys(
        source,
        source.kind() == crate::plots::PlotKind::Bar,
        categories,
    )?;
    let series_keys = crate::significance::series_keys(source, series_order)?;
    let cells = geometry::bar_index(prepared, 0..prepared.bars.len(), |_, _| {})?;
    let series_keys = index_keys(&series_keys)?;
    let mut points = Vec::new();
    let panel = data.source_facet_path();
    for (layer_index, layer) in source.bar_point_layers().iter().enumerate() {
        let context = format!("bar point layer {layer_index}");
        if layer.series_values().is_some() != has_series {
            return Err(Error::Data(
                format!("{context}: layer series configuration must match the bar chart").into(),
            ));
        }
        let count = layer.values().len();
        if count == 0 || layer.category_values().len() != count {
            return Err(Error::Data(
                format!("{context}: category and value columns must have equal non-zero lengths")
                    .into(),
            ));
        }
        if layer
            .series_values()
            .is_some_and(|series| series.len() != count)
        {
            return Err(Error::Data(
                format!("{context}: series and value columns must have equal lengths").into(),
            ));
        }
        let style = layer.point_style(theme);
        let (host, logical) = source.input_ref().positions().expect("bar positions");
        let address = crate::input::PositionLookup::new(
            host.values(),
            layer.category_values(),
            source.payload.native_scale,
            source.source_unit(source.payload.axis_order.pair([0, 1])[logical]),
        )?;
        let keys = crate::data::source::collect_source(
            category_keys.iter().map(|key| address.identity(key)),
        )?;
        let keys = index_keys(&keys)?;
        let slots = layer.route.slots(panel.as_ref(), count)?;
        crate::data::source::reserve_source(&mut points, slots.len())?;
        for row in slots {
            crate::operation::check()?;
            let resolve = |values: &crate::CategoryValues,
                           order: &std::collections::HashMap<RawKey, usize>,
                           role: &str| {
                let key = values.key_at(row).ok_or_else(|| {
                    Error::Data(
                        format!(
                            "{context}: value {:?} contains null at source row {row}",
                            values.original_name()
                        )
                        .into(),
                    )
                })?;
                order.get(&key).copied().ok_or_else(|| {
                    Error::Data(format!("{context}: unknown {role} {key:?} at row {row}").into())
                })
            };
            let key = address.get(row)?;
            let category_index = keys.get(&key).copied().ok_or_else(|| {
                Error::Data(format!("{context}: unknown category {key:?} at row {row}").into())
            })?;
            let series_index = layer
                .series_values()
                .map(|values| resolve(values, &series_keys, "series"))
                .transpose()?;
            let entity_index = *cells.get(&(category_index, series_index)).ok_or_else(|| Error::Data(format!(
                    "{context}: category/series at row {row} does not resolve to a prepared bar cell"
                ).into()))?;
            points.push(PreparedBarPoint {
                entity_index,
                layer_index,
                row_index: row,
                category_index,
                series_index,
                value: crate::data::strict_numeric_value(layer.values(), row, &context)?,
                style: style.clone(),
            });
        }
    }
    Ok(points)
}

/// Validate cardinality and strict values for typed ordinary-bar inputs.
#[expect(
    clippy::too_many_lines,
    reason = "one pass preserves source-row, facet, category, and series validation context"
)]
pub(crate) fn validate_cells(chart: &crate::builder::PlotDescription) -> Result<(), Error> {
    let column = |key: &str| {
        chart
            .data_column(key)
            .ok_or_else(|| Error::Data(format!("unknown semantic value {key:?}").into()))
    };
    let strings = |key: &str, context: &str| {
        let column = column(key)?;
        let crate::data::DataColumn::Category(values) = column else {
            return Err(Error::Data(
                format!("{context}: value {:?} must be categorical", column.name()).into(),
            ));
        };
        crate::data::strict_source_strings(values, None, context)
    };
    let numbers = |key: &str, context: &str| {
        let column = column(key)?;
        let crate::data::DataColumn::Numeric(values) = column else {
            return Err(Error::Data(
                format!("{context}: value {:?} must be numeric", column.name()).into(),
            ));
        };
        crate::data::strict_source_f64(values, None, context)
    };
    let x_col = chart
        .x_col()
        .ok_or_else(|| Error::Data("bar: x column not set".into()))?;
    let y_col = chart
        .y_col()
        .ok_or_else(|| Error::Data("bar: y column not set".into()))?;
    let input = chart
        .bar_input()
        .ok_or_else(|| Error::Data("ordinary bar input is not configured".into()))?;
    let direct = input.is_direct_records() || input.matrix().is_some();
    let counts = input.is_counts();
    let categories = strings(x_col, "bar")?;
    let values = if direct || counts {
        Vec::new()
    } else {
        numbers(y_col, "bar")?
    };
    let row_count = categories.len();
    if counts {
        if let Some(weights) = input.declared_weights() {
            weights.validate_rows(
                crate::stats::WeightKind::Case,
                row_count,
                chart.source_row_map(),
            )?;
        }
    }
    if let Some(matrix) = input.matrix() {
        let expected = [matrix.categories.len(), matrix.series.len()];
        if matrix.values.shape() != expected {
            return Err(Error::Data(
                format!(
                    "bar matrix expects [categories, series] = {expected:?}, got shape {:?}",
                    matrix.values.shape()
                )
                .into(),
            ));
        }
        if row_count != expected[0].saturating_mul(expected[1]) {
            return Err(Error::Data(
                "bar: matrix category/value length mismatch".into(),
            ));
        }
    }
    if let BarSource::Heights { values, .. } = &input.source {
        if values.len() != row_count {
            return Err(Error::Data("bar: height/value length mismatch".into()));
        }
    }
    if let BarSource::Spans { start, end, .. } = &input.source {
        if start.len() != row_count || end.len() != row_count {
            return Err(Error::Data(
                "bar: span start/end/value length mismatch".into(),
            ));
        }
    }
    let category_name = column(x_col)?.name();
    let facet_columns = {
        let (row, column, wrap, _) = chart.facet_columns();
        [row, column, wrap]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
    };
    let facet_values = facet_columns
        .iter()
        .map(|column| strings(column, "bar"))
        .collect::<Result<Vec<_>, _>>()?;
    let facet_names = facet_columns
        .iter()
        .map(|key| column(key).map(crate::data::DataColumn::name))
        .collect::<Result<Vec<_>, _>>()?;
    let mark_cells = (0..row_count)
        .map(|index| {
            let mut identity = String::new();
            for field in facet_values
                .iter()
                .map(|facet| facet[index].as_str())
                .chain(std::iter::once(categories[index].as_str()))
            {
                identity.push_str(&field.len().to_string());
                identity.push(':');
                identity.push_str(field);
            }
            identity
        })
        .collect::<Vec<_>>();
    let channels = crate::data::source_collective_channels(chart, Some(&mark_cells), "bar")?;
    if (!direct && !counts && categories.len() != values.len())
        || channels
            .groups
            .as_ref()
            .is_some_and(|groups| groups.len() != row_count)
        || facet_values.iter().any(|facet| facet.len() != row_count)
    {
        return Err(Error::Data(
            format!(
                "bar: category/value/series/facet length mismatch: categories={}, values={}, series={:?}, facets={:?}",
                categories.len(),
                values.len(),
                channels.groups.as_ref().map(Vec::len),
                facet_values.iter().map(Vec::len).collect::<Vec<_>>()
            )
            .into(),
        ));
    }

    let mut cells: Vec<(Vec<String>, usize)> = Vec::new();
    for index in 0..row_count {
        let mut key = facet_values
            .iter()
            .map(|facet| facet[index].clone())
            .collect::<Vec<_>>();
        key.push(categories[index].clone());
        if let Some(groups) = &channels.groups {
            key.push(groups[index].clone());
        }
        if let Some((_, rows)) = cells.iter_mut().find(|(existing, _)| existing == &key) {
            *rows += 1;
        } else {
            cells.push((key, 1));
        }
    }
    if cells.is_empty() {
        return Err(Error::Data(
            "bar input requires at least one rendered category cell".into(),
        ));
    }
    if let BarSource::Samples {
        statistic,
        error_bar,
        ..
    } = &input.source
    {
        validate_sample_statistic(statistic, error_bar.kind())?;
    }
    if let Some(units_column) = chart.bar_units_col() {
        if counts {
            return Err(Error::Data(
                "bar sampling units are sample-only and cannot be used with explicit counts".into(),
            ));
        }
        strings(units_column, "bar sampling units")?;
    }
    if !direct && !counts {
        if let Some((lower_column, upper_column)) = chart.bar_bound_cols() {
            let lower = numbers(lower_column, "bar estimate bounds")?;
            let upper = numbers(upper_column, "bar estimate bounds")?;
            for row in 0..values.len() {
                validate_endpoints(input, row, values[row], lower[row], upper[row])?;
            }
        }
    }
    for (key, rows) in cells {
        let mut labels = facet_names
            .iter()
            .zip(&key)
            .map(|(column, level)| format!("facet {column}={level}"))
            .collect::<Vec<_>>();
        let category_index = facet_columns.len();
        labels.push(format!("category {category_name}={}", key[category_index]));
        if let Some(series_name) = chart.group_name() {
            labels.push(format!("series {series_name}={}", key[category_index + 1]));
        }
        let cell = labels.join(", ");
        if !direct && !counts && !input.is_samples() && rows != 1 {
            return Err(Error::Data(
                format!(
                "bar estimate cell `{cell}` has {rows} finite observations; exactly one is required"
            )
                .into(),
            ));
        }
    }
    Ok(())
}

fn apply_category_order(
    prepared: &mut PreparedBars,
    categories: &mut Vec<String>,
    order: &CategoryOrder,
    mode: BarMode,
    is_subset: bool,
) -> Result<(), Error> {
    match order {
        CategoryOrder::Observed => Ok(()),
        CategoryOrder::Explicit(requested) => {
            let ordered = crate::data::explicit_category_order(
                categories,
                requested,
                "bar category order",
                is_subset,
            )?;
            let old_categories = std::mem::replace(categories, ordered);
            for bar in &mut prepared.bars {

                let label = &old_categories[bar.category_index];
                bar.category_index = categories
                    .iter()
                    .position(|candidate| candidate == label)
                    .ok_or_else(|| {
                        Error::Render(format!(
                            "bar category {label:?} was lost while applying explicit order"
                        ).into())
                    })?;
            }
            sort_source_by(&mut prepared.bars, |left, right| {
                (left.category_index, left.series_index).cmp(&(right.category_index, right.series_index))
            })?;
            Ok(())
        }
        CategoryOrder::Value(sort) if mode == BarMode::Single => {
            sort_single_values(prepared, categories, *sort)
        }
        CategoryOrder::Value(_) => Err(Error::Data(
            "bar: value-derived category order requires one ungrouped bar per category; use an explicit category order for grouped or stacked bars"
                .into(),
        )),
    }
}

fn sort_single_values(
    prepared: &mut PreparedBars,
    categories: &mut Vec<String>,
    sort: ValueSort,
) -> Result<(), Error> {
    let mut order = crate::data::source::collect_source((0..categories.len()).map(Ok))?;
    sort_source_by(&mut order, |left, right| {
        let left_value = prepared.bars[*left].end;
        let right_value = prepared.bars[*right].end;
        (match sort {
            ValueSort::Ascending => left_value.total_cmp(&right_value),
            ValueSort::Descending => right_value.total_cmp(&left_value),
        })
        .then_with(|| left.cmp(right))
    })?;
    let ordered = crate::data::source::collect_source(
        order
            .iter()
            .map(|index| crate::data::source::copy_source_string(&categories[*index])),
    )?;
    let bars = crate::data::source::collect_source(order.iter().enumerate().map(
        |(category_index, old_index)| {
            let mut bar = prepared.bars[*old_index].clone();
            bar.category_index = category_index;
            Ok(bar)
        },
    ))?;
    *categories = ordered;
    prepared.bars = bars;
    Ok(())
}

/// Legend entries for positioned series.
pub(crate) fn guide_sources(
    prepared: &PreparedBars,
    chart: &crate::builder::PlotDescription,
    binding: &CategoricalBinding,
    theme: &crate::theme::ResolvedTheme,

    colors: &CategoryColors,
    accents: &AccentColors,
    legend_inside: bool,
) -> Result<Vec<GuideSourceKey>, Error> {
    if chart.colors_by_sign() {
        let mut present = [false; 2];
        for bar in &prepared.bars {
            present[usize::from(bar.end < bar.start)] = true;
        }
        let mut entries = Vec::new();
        crate::data::source::reserve_source(&mut entries, 2)?;
        for decreasing in [false, true] {
            if present[usize::from(decreasing)] {
                entries.push(
                    GuideSourceKey::literal(
                        GuideEntryIdentity::bar_sign(decreasing),
                        LiteralDomain::BarSign,
                    )
                    .with_fill(
                        theme.marks.get_fills().get_bodies().get_bar_body(),
                        accents.color(usize::from(decreasing))?,
                        FillRole::BarBody,
                    ),
                );
            }
        }
        return Ok(entries);
    }

    let body = theme.marks.get_fills().get_bodies().get_bar_body();
    let mapped_outline = body
        .get_outline()
        .is_some_and(|outline| outline.mapped_width().is_some());
    let use_hatch = bar_uses_auxiliary_hatch(chart, theme, colors);
    let legend_backdrop = theme.known_legend_background(legend_inside);

    let mut entries = Vec::new();
    crate::data::source::reserve_source(&mut entries, binding.local_len())?;
    for label in prepared.observed_hue_levels(binding.local_values()) {
        let rgb = colors.color(label)?;
        let slot = colors.index_of_token(label);
        let fill = bar_fill_style(chart, theme, colors, rgb, slot, legend_backdrop)?;
        let mut key = GuideSourceKey::hue_only(chart.point_legend_identity(label)?)?
            .with_fill_style(fill, mapped_outline, FillRole::BarBody);
        if use_hatch {
            key = key.with_hue_auxiliary_area_hatch()?;
        }
        entries.push(key);
    }
    Ok(entries)
}

#[expect(
    clippy::too_many_arguments,
    reason = "direct bar records retain the prepared facet and series association in one pass"
)]
#[expect(
    clippy::type_complexity,
    reason = "original build outputs move directly into their axis and policy owners without a retained wrapper"
)]
fn prepare_direct(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    mode: BarMode,
    categories: &[String],
    groups: Option<&[String]>,
    hues: Option<(&crate::CategoryValues, &[String])>,
    series_order: Vec<String>,
    hue_order: Vec<String>,
    facet_identity: &crate::stats::cell::FacetIdentity,
    capture: bool,
) -> Result<(Vec<PreparedBar>, Vec<String>, Vec<String>, Vec<String>), Error> {
    let input = chart
        .bar_input()
        .ok_or_else(|| Error::Data("ordinary bar input is not configured".into()))?;
    if let Some(matrix) = input.matrix() {
        let expected = [matrix.categories.len(), matrix.series.len()];
        let actual = matrix.values.shape();
        if actual != expected {
            return Err(Error::Data(
                format!(
                    "bar matrix expects [categories, series] = {expected:?}, got shape {actual:?}"
                )
                .into(),
            ));
        }
    }
    let row_count = data.height();
    if categories.len() != row_count {
        return Err(Error::Data("bar: category/value length mismatch".into()));
    }
    if mode != BarMode::Single {
        let groups = groups
            .ok_or_else(|| Error::Data("clustered/stacked bar requires a series column".into()))?;
        if groups.len() != row_count {
            return Err(Error::Data(
                "bar: category/value/series length mismatch".into(),
            ));
        }
    }
    let _ = facet_identity;
    let mut category_levels = Vec::new();
    let mut series_levels = series_order;
    let mut hue_levels = hue_order;
    let mut bars = Vec::new();
    crate::data::source::reserve_source(&mut bars, row_count)?;
    for (row, category) in categories.iter().take(row_count).enumerate() {
        crate::operation::check()?;
        let category_index = level_index(&mut category_levels, category.clone())?;
        let series_index = if mode == BarMode::Single {
            None
        } else {
            let label = groups
                .and_then(|groups| groups.get(row))
                .ok_or_else(|| Error::Data("bar series is missing a row".into()))?;
            Some(level_index(&mut series_levels, label.clone())?)
        };
        let hue_key = prepare_hue_key(
            hues,
            row,
            &mut hue_levels,
            bars.iter()
                .filter_map(|bar: &PreparedBar| bar.hue_key.as_ref()),
        )?;
        let absolute_estimate = input.matrix().is_some() && !input.is_heights();
        let value = if absolute_estimate {
            let values = input
                .numeric_values()
                .ok_or_else(|| Error::Data("bar matrix estimate values are missing".into()))?;
            let slot = data.row_index(row);
            let value = values
                .get(slot)
                .ok_or_else(|| Error::Data("bar matrix estimate row is missing".into()))?
                .ok_or_else(|| Error::Data("bar matrix estimate contains null".into()))?;
            if !value.is_finite() {
                return Err(Error::Data("bar matrix estimate must be finite".into()));
            }
            value
        } else {
            0.0
        };
        let entity_slot = bars.len();
        bars.push(PreparedBar {
            category_index,
            series_index,
            hue_key,
            start: 0.0,
            end: value,
            segment: value,
            temporal_segment: None,
            temporal_endpoints: None,
            entity_slot,
            nonzero: value != 0.0,
            interval: None,
            first_row: Some(row),
            draw_interval: true,
            scientific: capture.then(|| BarScientific {
                value,
                slots: vec![row].into(),
                endpoint: None,
            }),
            line_alpha: None,
            fill_alpha: None,
            width: None,
            gap: None,
            baseline: None,
        });
    }
    if bars.is_empty() {
        return Err(Error::Data("bar: no groups".into()));
    }
    Ok((bars, category_levels, series_levels, hue_levels))
}

#[expect(
    clippy::type_complexity,
    reason = "original build outputs move directly into their axis and policy owners without a retained wrapper"
)]
fn prepare_single(
    categories: Vec<String>,
    hues: Option<(&crate::CategoryValues, &[String])>,
    values: Vec<f64>,
    mut hue_levels: Vec<String>,
    summary: BarSummaryInput<'_>,
) -> Result<(Vec<PreparedBar>, Vec<String>, Vec<String>, Vec<String>), Error> {
    let mut category_levels = Vec::new();
    let mut groups: Vec<SingleBarCell<'_>> = Vec::new();
    for (row, (category, value)) in categories.into_iter().zip(values).enumerate() {
        let category_index = level_index(&mut category_levels, category)?;
        let hue_key = prepare_hue_key(
            hues,
            row,
            &mut hue_levels,
            groups.iter().filter_map(|cell| cell.hue_key.as_ref()),
        )?;
        if let Some(index) = crate::data::source::source_position(&groups, |cell| {
            cell.category_index == category_index
        }) {
            let cell = &mut groups[index];
            crate::data::source::reserve_source(&mut cell.values, 1)?;
            cell.values.push(value);
            retain_scientific_slot(
                &mut cell.slots,
                summary.capture || summary.callback_rows.is_some(),
                row,
            )?;
            if let Some(units) = summary.units {
                crate::data::source::reserve_source(&mut cell.units, 1)?;
                cell.units.push(units[row].as_slice());
            }
        } else {
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push(SingleBarCell {
                first_row: row,
                slots: first_scientific_slot(
                    summary.capture || summary.callback_rows.is_some(),
                    row,
                )?,
                category_index,
                hue_key,
                values: crate::data::source::collect_source(std::iter::once(Ok(value)))?,
                units: summary
                    .units
                    .map(|units| {
                        crate::data::source::collect_source(std::iter::once(Ok(
                            units[row].as_slice()
                        )))
                    })
                    .transpose()?
                    .unwrap_or_default(),
            });
        }
    }
    if groups.is_empty() {
        return Err(Error::Data("bar: no groups".into()));
    }

    let mut bars = Vec::new();
    crate::data::source::reserve_source(&mut bars, groups.len())?;
    for cell in groups {
        let category = &category_levels[cell.category_index];
        let (value, interval) = summarize(
            &cell.values,
            &cell.slots,
            summary.units.map(|_| cell.units.as_slice()),
            || format!("category {category:?}"),
            category,
            None,
            summary,
        )?;
        let entity_slot = bars.len();
        bars.push(PreparedBar {
            category_index: cell.category_index,
            series_index: None,
            hue_key: cell.hue_key,
            start: 0.0,
            end: value,
            segment: value,
            temporal_segment: None,
            temporal_endpoints: None,
            entity_slot,
            nonzero: value != 0.0,
            interval,
            first_row: Some(cell.first_row),
            draw_interval: true,
            scientific: summary.capture.then(|| BarScientific {
                value,
                slots: cell.slots.into(),
                endpoint: None,
            }),
            line_alpha: None,
            fill_alpha: None,
            width: None,
            gap: None,
            baseline: None,
        });
    }

    Ok((bars, category_levels, Vec::new(), hue_levels))
}

#[expect(
    clippy::type_complexity,
    reason = "original build outputs move directly into their axis and policy owners without a retained wrapper"
)]
#[expect(
    clippy::too_many_lines,
    reason = "grouped bar preparation preserves ordered cells and summary diagnostics"
)]
fn prepare_grouped(
    categories: Vec<String>,
    series: Vec<String>,
    hues: Option<(&crate::CategoryValues, &[String])>,
    values: Vec<f64>,
    series_order: Vec<String>,
    hue_order: Vec<String>,
    summary: BarSummaryInput<'_>,
) -> Result<(Vec<PreparedBar>, Vec<String>, Vec<String>, Vec<String>), Error> {
    if categories.len() != series.len() || categories.len() != values.len() {
        return Err(Error::Data(
            "bar: category/value/series length mismatch".into(),
        ));
    }
    let mut category_levels = Vec::new();
    let mut series_levels = series_order;
    let mut hue_levels = hue_order;
    let mut groups: Vec<GroupedBarCell<'_>> = Vec::new();

    for (row, ((category, series_label), value)) in
        categories.into_iter().zip(series).zip(values).enumerate()
    {
        let category_index = level_index(&mut category_levels, category)?;
        let series_index = level_index(&mut series_levels, series_label)?;
        let hue_key = prepare_hue_key(
            hues,
            row,
            &mut hue_levels,
            groups.iter().filter_map(|cell| cell.hue_key.as_ref()),
        )?;
        if let Some(index) = crate::data::source::source_position(&groups, |cell| {
            cell.category_index == category_index && cell.series_index == series_index
        }) {
            let cell = &mut groups[index];
            crate::data::source::reserve_source(&mut cell.values, 1)?;
            cell.values.push(value);
            retain_scientific_slot(
                &mut cell.slots,
                summary.capture || summary.callback_rows.is_some(),
                row,
            )?;
            if let Some(units) = summary.units {
                crate::data::source::reserve_source(&mut cell.units, 1)?;
                cell.units.push(units[row].as_slice());
            }
        } else {
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push(GroupedBarCell {
                first_row: row,
                slots: first_scientific_slot(
                    summary.capture || summary.callback_rows.is_some(),
                    row,
                )?,
                category_index,
                series_index,
                hue_key,
                values: crate::data::source::collect_source(std::iter::once(Ok(value)))?,
                units: summary
                    .units
                    .map(|units| {
                        crate::data::source::collect_source(std::iter::once(Ok(
                            units[row].as_slice()
                        )))
                    })
                    .transpose()?
                    .unwrap_or_default(),
            });
        }
    }
    if groups.is_empty() {
        return Err(Error::Data("bar: no groups".into()));
    }

    let mut bars = Vec::new();
    crate::data::source::reserve_source(&mut bars, groups.len())?;
    for cell in groups {
        let context = || {
            format!(
                "category {:?}, series {:?}",
                category_levels[cell.category_index], series_levels[cell.series_index]
            )
        };
        let (value, interval) = summarize(
            &cell.values,
            &cell.slots,
            summary.units.map(|_| cell.units.as_slice()),
            context,
            &category_levels[cell.category_index],
            Some(&series_levels[cell.series_index]),
            summary,
        )?;
        let entity_slot = bars.len();
        bars.push(PreparedBar {
            category_index: cell.category_index,
            series_index: Some(cell.series_index),
            hue_key: cell.hue_key,
            start: 0.0,
            end: value,
            segment: value,
            temporal_segment: None,
            temporal_endpoints: None,
            entity_slot,
            nonzero: value != 0.0,
            interval,
            first_row: Some(cell.first_row),
            draw_interval: true,
            scientific: summary.capture.then(|| BarScientific {
                value,
                slots: cell.slots.into(),
                endpoint: None,
            }),
            line_alpha: None,
            fill_alpha: None,
            width: None,
            gap: None,
            baseline: None,
        });
    }

    Ok((bars, category_levels, series_levels, hue_levels))
}

#[expect(
    clippy::type_complexity,
    reason = "original build outputs move directly into their axis and policy owners without a retained wrapper"
)]
fn prepare_stacked(
    chart: &PlotDescription,
    categories: Vec<String>,
    series: Vec<String>,
    hues: Option<(&crate::CategoryValues, &[String])>,
    values: Vec<f64>,
    (series_order, hue_order): (Vec<String>, Vec<String>),
    capture: bool,
) -> Result<(Vec<PreparedBar>, Vec<String>, Vec<String>, Vec<String>), Error> {
    if categories.len() != series.len() || categories.len() != values.len() {
        return Err(Error::Data(
            "bar: category/value/series length mismatch".into(),
        ));
    }
    let mut category_levels = Vec::new();
    let mut series_levels = series_order;
    let mut hue_levels = hue_order;
    let mut groups: Vec<GroupedBarCell<'_>> = Vec::new();

    for (row, ((category, series_label), value)) in
        categories.into_iter().zip(series).zip(values).enumerate()
    {
        let category_index = level_index(&mut category_levels, category)?;
        let series_index = level_index(&mut series_levels, series_label)?;
        let hue_key = prepare_hue_key(
            hues,
            row,
            &mut hue_levels,
            groups.iter().filter_map(|cell| cell.hue_key.as_ref()),
        )?;
        if let Some(index) = crate::data::source::source_position(&groups, |cell| {
            cell.category_index == category_index && cell.series_index == series_index
        }) {
            let cell = &mut groups[index];
            crate::data::source::reserve_source(&mut cell.values, 1)?;
            cell.values.push(value);
            retain_scientific_slot(&mut cell.slots, capture, row)?;
        } else {
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push(GroupedBarCell {
                first_row: row,
                slots: first_scientific_slot(capture, row)?,
                category_index,
                series_index,
                hue_key,
                values: crate::data::source::collect_source(std::iter::once(Ok(value)))?,
                units: Vec::new(),
            });
        }
    }
    if groups.is_empty() {
        return Err(Error::Data("bar: no groups".into()));
    }
    let bars = stacked_segments(chart, &mut groups, &category_levels, capture)?;
    Ok((bars, category_levels, series_levels, hue_levels))
}

// Use the same exact signed prefixes as Stackplot. Only observed cells enter
// each denominator. Restore series-major paint and entity order afterwards.
fn stacked_segments(
    chart: &PlotDescription,
    groups: &mut [GroupedBarCell<'_>],
    categories: &[String],
    capture: bool,
) -> Result<Vec<PreparedBar>, Error> {
    use crate::data::source::{collect_source, reserve_source, sort_source_by};
    use crate::plots::stack::{prefixes, rounded, StackNorm};
    use num_rational::BigRational;
    use num_traits::{Signed, Zero};
    let norm = chart.stack.normalization;
    let logical = measurements::value_axis(chart);
    let side = chart.payload.axis_order.pair([0, 1])[logical];
    if chart.input_unit(side).is_some_and(|u| !u.is_additive()) {
        return Err(Error::Data("stacked bars require additive contributions; use differences for temperatures and linear values for logarithmic quantities".into()));
    }
    let target = if norm == StackNorm::None {
        None
    } else {
        crate::plots::stack::share_target(chart.estimate_unit(logical))?
    };
    let mut bars = Vec::new();
    reserve_source(&mut bars, groups.len())?;
    sort_source_by(groups, |a, b| {
        (a.category_index, a.series_index).cmp(&(b.category_index, b.series_index))
    })?;
    for stack in groups.chunk_by_mut(|a, b| a.category_index == b.category_index) {
        let sums = collect_source(stack.iter().map(|cell| {
            let mut sum = crate::numeric::binary::BinarySum::new();
            for &value in &cell.values {
                crate::operation::check()?;
                sum.add_value(value);
            }
            Ok(BigRational::new(
                sum.finish(),
                num_bigint::BigInt::from(1_u8) << 1074,
            ))
        }))?;
        let parts = prefixes(sums.iter().map(|v| (v, v.is_negative())), norm).map_err(|e| {
            e.with_prefix(&format!(
                "stacked bar category {:?}",
                categories[stack[0].category_index]
            ))
        })?;
        for (cell, part) in stack.iter_mut().zip(parts) {
            let convert = |q: &BigRational| {
                target
                    .as_ref()
                    .map_or_else(|| rounded(q), |map| map.convert_ratio(q))
                    .map_err(|e| match e {
                        Error::Render(_) => Error::Data(
                            format!(
                                "bar: stack geometry for category {:?} is not representable",
                                categories[cell.category_index]
                            )
                            .into(),
                        ),
                        _ => e,
                    })
            };
            let start = convert(&part.start)?;
            let end = convert(&part.end)?;
            let segment = convert(&part.thickness)?;
            let nonzero = !part.thickness.is_zero();
            bars.push(PreparedBar {
                category_index: cell.category_index,
                series_index: Some(cell.series_index),
                hue_key: cell.hue_key.take(),
                start,
                end,
                segment,
                temporal_segment: None,
                temporal_endpoints: None,
                entity_slot: 0,
                nonzero,
                interval: None,
                first_row: None,
                draw_interval: false,
                scientific: capture.then(|| BarScientific {
                    value: segment,
                    slots: std::mem::take(&mut cell.slots).into(),
                    endpoint: None,
                }),
                line_alpha: None,
                fill_alpha: None,
                width: None,
                gap: None,
                baseline: None,
            });
        }
    }
    sort_source_by(&mut bars, |a, b| {
        (a.series_index, a.category_index).cmp(&(b.series_index, b.category_index))
    })?;
    for (i, bar) in bars.iter_mut().enumerate() {
        crate::operation::check()?;
        bar.entity_slot = i;
    }
    Ok(bars)
}

#[expect(
    clippy::type_complexity,
    reason = "same prepared data and category, series and hue orders as the other bar inputs"
)]
fn prepare_counts(
    data: PlotData<'_, '_>,
    categories: Vec<String>,
    series: Option<Vec<String>>,
    hues: Option<(&crate::CategoryValues, &[String])>,
    mut series_levels: Vec<String>,
    mut hue_levels: Vec<String>,
    summary: BarSummaryInput<'_>,
) -> Result<(Vec<PreparedBar>, Vec<String>, Vec<String>, Vec<String>), Error> {
    use crate::data::source::{push_source, reserve_source, source_position};

    struct Cell {
        category: usize,
        series: Option<usize>,
        hue: Option<CategoryKey>,
        rows: Vec<usize>,
    }
    if series.as_ref().is_some_and(|v| v.len() != categories.len()) {
        return Err(Error::Data("bar: category/series length mismatch".into()));
    }
    let mut categories_order = Vec::new();
    let mut cells: Vec<Cell> = Vec::new();
    let mut series = series.map(Vec::into_iter);
    for (row, category) in categories.into_iter().enumerate() {
        crate::operation::check()?;
        let category = level_index(&mut categories_order, category)?;
        let series = series
            .as_mut()
            .and_then(Iterator::next)
            .map(|key| level_index(&mut series_levels, key))
            .transpose()?;
        let hue = prepare_hue_key(
            hues,
            row,
            &mut hue_levels,
            cells.iter().filter_map(|cell| cell.hue.as_ref()),
        )?;
        let index = if let Some(index) = source_position(&cells, |cell| {
            cell.category == category && cell.series == series
        }) {
            index
        } else {
            let index = cells.len();
            push_source(
                &mut cells,
                Cell {
                    category,
                    series,
                    hue,
                    rows: Vec::new(),
                },
            )?;
            index
        };
        push_source(&mut cells[index].rows, row)?;
    }
    if cells.is_empty() {
        return Err(Error::Data("bar: no groups".into()));
    }
    let mut bars = Vec::new();
    reserve_source(&mut bars, cells.len())?;
    for cell in cells {
        let total = count_mass(data, &cell.rows, summary.input.count_weights())?;
        bars.push(PreparedBar {
            first_row: cell.rows.first().copied(),
            scientific: summary.capture.then(|| BarScientific {
                value: total,
                slots: cell.rows.into(),
                endpoint: None,
            }),
            category_index: cell.category,
            series_index: cell.series,
            hue_key: cell.hue,
            start: 0.0,
            end: total,
            segment: total,
            temporal_segment: None,
            temporal_endpoints: None,
            entity_slot: bars.len(),
            nonzero: total != 0.0,
            interval: None,
            draw_interval: false,
            line_alpha: None,
            fill_alpha: None,
            width: None,
            gap: None,
            baseline: None,
        });
    }
    Ok((bars, categories_order, series_levels, hue_levels))
}

fn count_mass(
    data: PlotData<'_, '_>,
    rows: &[usize],
    weights: Option<&crate::NumericValues>,
) -> crate::Result<f64> {
    let Some(weights) = weights else {
        return Ok(rows.len() as f64);
    };
    let mut sum = crate::numeric::binary::BinarySum::new();
    for &row in rows {
        crate::operation::check()?;
        let slot = data.row_index(row);
        let weight = weights
            .get(slot)
            .flatten()
            .filter(|w| w.is_finite() && *w >= 0.)
            .ok_or_else(|| {
                Error::Data(
                    format!("bar counts require a finite nonnegative weight at slot {slot}").into(),
                )
            })?;
        sum.add_value(weight);
    }
    crate::numeric::binary::signed_ratio(sum.finish(), num_bigint::BigUint::from(1_u8) << 1074)
        .map_err(|_| Error::Data("bar count weight sum exceeds finite range".into()))
}

fn prepare_hue_key<'a>(
    hues: Option<(&crate::CategoryValues, &[String])>,
    row: usize,
    levels: &mut Vec<String>,
    mut existing: impl Iterator<Item = &'a CategoryKey>,
) -> Result<Option<CategoryKey>, Error> {
    hues.map(|(source, hues)| {
        let index = level_index(levels, crate::data::source::copy_source_string(&hues[row])?)?;
        let value = levels[index].as_str();
        if let Some(key) = existing.find(|key| key.as_ref().value == value) {
            Ok(key.clone())
        } else {
            Ok(CategoryKey::from_raw(
                source.raw_field(),
                source.raw_category(value)?,
            ))
        }
    })
    .transpose()
}

fn level_index(levels: &mut Vec<String>, label: String) -> Result<usize, Error> {
    if let Some(index) = crate::data::source::source_position(levels, |existing| existing == &label)
    {
        Ok(index)
    } else {
        let index = levels.len();
        crate::data::source::reserve_source(levels, 1)?;
        levels.push(label);
        Ok(index)
    }
}

fn summarize(
    values: &[f64],
    slots: &[usize],
    units: Option<&[&[u8]]>,
    context: impl Fn() -> String,
    category: &str,
    series: Option<&str>,
    summary: BarSummaryInput<'_>,
) -> Result<(f64, Option<(f64, f64)>), Error> {
    let contextualize = |error| match error {
        Error::Data(reason) => Error::Data(reason.with_prefix(&format!("bar: {}", context()))),
        error => error,
    };
    match &summary.input.source {
        BarSource::Samples {
            error_bar,
            statistic,
            ..
        } => {
            let category = summary
                .category
                .key_for_level(category)
                .ok_or_else(|| stat_error("category has no original key"))?;
            let series = series
                .map(|name| {
                    summary
                        .series
                        .and_then(|v| v.key_for_level(name))
                        .ok_or_else(|| stat_error("series has no original key"))
                })
                .transpose()?;
            let members = summary
                .callback_rows
                .map(|rows| rows.select(slots))
                .transpose()?;
            let view = members.as_ref().map(|rows| SampleView {
                position: None,
                values,
                rows,
                category: Some(&category),
                dimensions: summary.dimensions,
                series: series.as_ref(),
                estimate: None,
                unit: summary
                    .input
                    .numeric_values()
                    .and_then(crate::NumericValues::get_unit),
            });
            cell::summarize(
                view.map_or(Observations::Plain(values), Observations::Aligned),
                units,
                CellKey {
                    facets: summary.facet_identity,
                    position: &category,
                    series: series.as_ref(),
                },
                statistic,
                error_bar.kind(),
            )
            .map_err(contextualize)
        }
        BarSource::Estimates { .. } | BarSource::Intervals { .. } => match values {
            [value] if value.is_finite() => Ok((*value, None)),
            _ => Err(Error::Data(
                format!(
                    "bar: {} precomputed estimates require exactly one finite value, got {}",
                    context(),
                    values.len()
                )
                .into(),
            )),
        },
        BarSource::Heights { .. } | BarSource::Spans { .. } | BarSource::Counts { .. } => {
            Err(Error::Data(
                format!(
                    "bar: {} supplied heights/spans/counts do not use cell summaries",
                    context()
                )
                .into(),
            ))
        }
    }
}

/// The selected value channel is the same quantity in either orientation,
/// before grouping into means or signed sums. Estimates have no raw sample.
fn sample_range(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    mode: BarMode,
    values: &[f64],
) -> crate::Result<Option<(f64, f64)>> {
    if data.facet_shrink() == Some(false)
        && (mode == BarMode::Stacked
            || chart
                .bar_input()
                .is_some_and(|input| input.is_samples() && !input.custom_summary()))
    {
        Ok(Some(crate::data::min_max(values.iter().copied(), "bar")?))
    } else {
        Ok(None)
    }
}

fn value_range(bars: &[PreparedBar]) -> Result<(f64, f64), Error> {
    let mut range = (f64::INFINITY, f64::NEG_INFINITY);
    for bar in bars {
        let (low, high) = bar.drawn_interval().unwrap_or((bar.end, bar.end));
        if [bar.start, bar.end, low, high]
            .iter()
            .any(|value| !value.is_finite())
        {
            return Err(Error::Data(
                "bar: derived statistics or geometry are not finite".into(),
            ));
        }
        // A percentile interval need not contain the sample mean.
        range = (
            range.0.min(bar.start).min(bar.end).min(low),
            range.1.max(bar.start).max(bar.end).max(high),
        );
    }
    Ok(range)
}

#[cfg(test)]
mod alpha_tests;
#[cfg(test)]
mod summary_tests;
