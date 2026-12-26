//! Observation ticks in source order. A panel may have no events on its clock.
//! Such a panel supplies lane positions but no measured clock extent.

#![expect(
    clippy::cast_precision_loss,
    reason = "category indices are bounded plotting coordinates"
)]

use std::collections::HashMap;

use crate::alpha::{
    marks::{line_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::data::category::CategoryKey;
use crate::data::source::{copy_source_string, reserve_source};
use crate::data::{AxisValues, PlotData};
use crate::decorations::legend::source::LineRole;
use crate::decorations::legend::GuideSourceKey;
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::ElementRole;
use crate::render::backend::{with_clip, Backend, LineStyle, Point2D};
use crate::theme::CategoryColors;
use crate::{Color, Error, Result};

#[derive(Debug)]
pub(super) struct Tick {
    pub(super) value: f64,
    hue: Option<usize>,
    pub(super) line_alpha: ObservationAlpha,
}

#[derive(Debug)]
pub(crate) struct TickMarks {
    pub(super) records: Vec<Tick>,
    hue_levels: Vec<String>,
}

pub(super) struct PreparedTicks {
    pub(super) marks: TickMarks,
    pub(super) range: Option<(f64, f64)>,
    pub(super) categories: Option<Vec<String>>,
    pub(super) hues: Vec<CategoryKey>,
}

pub(super) struct TickStyles {
    series: Vec<LineStyle>,
    default: LineStyle,
}

impl TickStyles {
    pub(super) fn line(&self, tick: &Tick) -> LineStyle {
        let style = tick.hue.map_or(&self.default, |index| &self.series[index]);
        line_style(tick.line_alpha.value, style.clone())
    }
}

pub(super) fn axis_spec(chart: &PlotDescription, side: usize) -> &crate::layout::AuthoredAxisSpec {
    if side == 0 {
        chart.x_axis_spec()
    } else {
        chart.y_axis_spec()
    }
}

#[derive(Default)]
struct Levels {
    indices: HashMap<String, usize>,
    labels: Vec<String>,
}

impl Levels {
    fn index(&mut self, name: &str) -> Result<usize> {
        if let Some(&index) = self.indices.get(name) {
            return Ok(index);
        }
        let index = self.labels.len();
        reserve_source(&mut self.labels, 1)?;
        self.indices.insert(copy_source_string(name)?, index);
        self.labels.push(copy_source_string(name)?);
        Ok(index)
    }
}

impl Levels {
    fn position(
        &mut self,
        values: &AxisValues,
        slot: usize,
        row: usize,
        role: &str,
    ) -> Result<usize> {
        match values {
            AxisValues::Category(cat) => {
                self.index(crate::data::strict_category_at(cat, slot, row, role)?)
            }
            AxisValues::Keys(keys) => {
                let key = keys.get(slot).flatten().ok_or_else(|| {
                    Error::Data(format!("{role} contains null at source row {row}").into())
                })?;
                self.index(&crate::labels::format_raw_key_identity(key))
            }
            _ => unreachable!("categorical input checked above"),
        }
    }
}

// Fixed facet axes use the first appearance in the complete input. A free
// axis is trained by `coordinates` on the panel's own observations.
pub(super) fn facet_levels(chart: &PlotDescription) -> Result<Option<Vec<String>>> {
    use crate::input::PlotInput;
    let (values, side, role) = match chart.input_ref() {
        PlotInput::Eventplot {
            times, orientation, ..
        } => (
            times,
            super::eventplot::time_axis_index(*orientation),
            "eventplot time",
        ),
        PlotInput::Rugplot { values, .. } => (
            values,
            super::rugplot::value_axis_index(super::rugplot::physical_side(chart)),
            "rugplot value",
        ),
        _ => return Ok(None),
    };
    if !chart.facet_scales_spec().shared()[side]
        || !matches!(values, AxisValues::Category(_) | AxisValues::Keys(_))
    {
        return Ok(None);
    }
    let mut levels = Levels::default();
    for slot in 0..chart.row_count() {
        crate::operation::check()?;
        let row = chart
            .source_row_map()
            .and_then(|rows| rows.get(slot))
            .unwrap_or(slot);
        levels.position(values, slot, row, role)?;
    }
    Ok(Some(levels.labels))
}
fn coordinates(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    values: &AxisValues,
    side: usize,
    shared: Option<&[String]>,
    role: &str,
) -> Result<(Vec<f64>, Option<Vec<String>>)> {
    if data.height() == 0 {
        return Ok((Vec::new(), None));
    }
    if !matches!(values, AxisValues::Category(_) | AxisValues::Keys(_)) {
        // Rug inputs keep their logical column key when the hosting edge moves.
        let logical = match chart.input_ref() {
            crate::input::PlotInput::Rugplot { side, .. } => {
                super::rugplot::value_axis_index(*side)
            }
            _ => side,
        };
        let column = if logical == 0 {
            chart.x_col()
        } else {
            chart.y_col()
        }
        .ok_or_else(|| Error::Data(format!("{role} column not set").into()))?;
        let resolved = crate::data::strict_finite_f64(data, column, role)?;
        let scale = &axis_spec(chart, side).scale;
        for &value in &resolved {
            crate::operation::check()?;
            scale
                .forward(value)
                .map_err(|err| Error::Data(format!("{role}: {err}").into()))?;
        }
        return Ok((resolved, None));
    }
    let mut levels = Levels::default();
    for name in shared.unwrap_or_default() {
        levels.index(name)?;
    }
    let mut resolved = Vec::new();
    reserve_source(&mut resolved, data.height())?;
    for row in 0..data.height() {
        crate::operation::check()?;
        let slot = data.row_index(row);
        let index = levels.position(values, slot, data.source_row(row), role)?;
        resolved.push(index as f64 + 0.5);
    }
    Ok((resolved, Some(levels.labels)))
}

pub(super) fn prepare(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    values: &AxisValues,
    side: usize,
    shared: Option<&[String]>,
    role: &'static str,
) -> Result<PreparedTicks> {
    let (resolved, categories) = coordinates(chart, data, values, side, shared, role)?;
    let range = if let Some(levels) = &categories {
        Some((0.0, levels.len() as f64))
    } else if resolved.is_empty() {
        None
    } else {
        Some(crate::data::min_max(resolved.iter().copied(), role)?)
    };
    let count = data.height();
    if let Some(group) = chart.legend_group_values() {
        if group.len() != chart.row_count() {
            return Err(Error::Data(
                format!(
                    "{role}: group has {} rows for {} observations",
                    group.len(),
                    chart.row_count()
                )
                .into(),
            ));
        }
        for row in 0..count {
            crate::operation::check()?;
            crate::data::strict_category_at(
                group,
                data.row_index(row),
                data.source_row(row),
                "group",
            )?;
        }
        crate::data::group_key::StatisticalGroups::new(
            chart.legend_group_values(),
            chart.legend_hue_values(),
        )
        .validate_alias(
            chart.payload.overlay_row_mask.as_deref(),
            chart.source_row_map(),
        )?;
    }

    let line_alpha_spec =
        chart.prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Observation, &[])?;

    let mut levels = Levels::default();
    let hue = chart.legend_hue_values();
    let mut records = Vec::new();
    reserve_source(&mut records, count)?;
    for (row, value) in resolved.into_iter().enumerate() {
        crate::operation::check()?;
        let line_alpha = ObservationAlpha::resolve(data, &line_alpha_spec, row)?;
        let hue = hue
            .map(|column| {
                let label = crate::data::strict_category_at(
                    column,
                    line_alpha.slot,
                    line_alpha.source_row,
                    "hue",
                )?;
                levels.index(label)
            })
            .transpose()?;
        records.push(Tick {
            value,
            hue,
            line_alpha,
        });
    }
    let hue_levels = levels.labels;
    let mut hues = Vec::new();
    if let Some(source) = hue {
        reserve_source(&mut hues, hue_levels.len())?;
        let field = source.raw_field();
        for label in &hue_levels {
            hues.push(CategoryKey::from_raw(
                field.clone(),
                source.raw_category(label)?,
            ));
        }
    }
    chart.validate_categorical_colors(hue_levels.iter().map(String::as_str))?;
    Ok(PreparedTicks {
        marks: TickMarks {
            records,
            hue_levels,
        },
        range,
        categories,
        hues,
    })
}

impl TickMarks {
    pub(super) fn styles(
        &self,
        colors: &CategoryColors,
        theme: &crate::theme::ResolvedTheme,
    ) -> Result<TickStyles> {
        let series = crate::data::source::collect_source(
            self.hue_levels
                .iter()
                .map(|label| Ok(base_line_style(theme, Some(colors.color(label)?)))),
        )?;
        Ok(TickStyles {
            series,
            default: base_line_style(theme, None),
        })
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.records.len() as u128
    }

    pub(crate) fn color_keys(&self) -> impl Iterator<Item = &str> + Clone {
        self.hue_levels.iter().map(String::as_str)
    }

    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let stroke_style = base_line_style(theme, None);
        for record in &self.records {
            guide.line(
                AlphaGlyphRole::Line,
                AlphaUnitKind::Observation,
                AlphaUnit::observation(record.line_alpha),
                record.line_alpha.value,
                stroke_style.clone(),
                false,
            )?;
        }
        Ok(())
    }

    pub(super) fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<std::sync::Arc<CategoryColors>> {
        if let Some(global) = binding.parent.as_deref() {
            binding.resolve(global.values(), theme, resources)
        } else {
            binding.resolve(self.color_keys(), theme, resources)
        }
    }

    pub(crate) fn group_order(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
    ) -> Result<Vec<usize>> {
        if let Some(global) = binding.parent.as_deref() {
            let mut order = Vec::new();
            reserve_source(&mut order, self.hue_levels.len())?;
            for key in global.values() {
                if let Some(idx) = self.hue_levels.iter().position(|label| label == key) {
                    order.push(idx);
                }
            }
            for idx in 0..self.hue_levels.len() {
                if !order.contains(&idx) {
                    order.push(idx);
                }
            }
            Ok(order)
        } else {
            Ok((0..self.hue_levels.len()).collect())
        }
    }

    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[usize],
    ) -> Result<Vec<GuideSourceKey>> {
        let colors = self.resolved_colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        if chart.hue_col().is_some() {
            reserve_source(&mut entries, order.len())?;
            for &idx in order {
                let Some(label) = self.hue_levels.get(idx).map(String::as_str) else {
                    continue;
                };
                let color = colors.color(label)?;
                let identity = chart.point_legend_identity(label)?;
                let entry = GuideSourceKey::hue_only(identity)?
                    .with_line(base_line_style(theme, Some(color)), LineRole::SeriesLine);
                entries.push(entry);
            }
        }
        Ok(entries)
    }
}

pub(crate) fn base_line_style(
    theme: &crate::theme::ResolvedTheme,
    color: Option<(u8, u8, u8)>,
) -> LineStyle {
    let mut style = theme
        .marks
        .get_strokes()
        .get_curves()
        .get_histogram_rug()
        .backend_style();
    if let Some((r, g, b)) = color {
        style.color = Color::rgb(r, g, b);
    }
    style
}

#[derive(Debug)]
struct DrawnTick {
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<crate::data::GroupKey>,
    segments: std::ops::Range<usize>,
    style: LineStyle,
}

#[derive(Debug)]
pub(crate) struct TickPayload {
    clip: crate::layout::PixelRect,
    role: ElementRole,
    segments: Vec<[Point2D; 2]>,
    items: Vec<DrawnTick>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl TickPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |backend| {
            for item in &self.items {
                let tag = PrimaryMarkTag::role(self.role)
                    .with_row(item.row_slot, item.row_id)
                    .with_group(item.group_key.clone());
                with_mark_tag(backend, &tag, |b| {
                    self.segments[item.segments.clone()]
                        .iter()
                        .try_for_each(|piece| b.draw_line(piece, &item.style))
                })?;
            }
            Ok(())
        })
    }
}

// A style length is measured across the whole panel. Intersect the resulting
// screen stroke with the retained pieces of its perpendicular axis, without
// shortening the gaps or extending the stroke to compensate for missing ink.
pub(super) fn append_screen_tick(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    value_side: usize,
    along: f64,
    start: f64,
    end: f64,
) -> Result<()> {
    let panel = projection.panel_box();
    let (min, max, gaps, reversed) = if value_side == 0 {
        (
            panel.y0,
            panel.y1,
            projection.y_gap_fractions(),
            projection.y_reversed(),
        )
    } else {
        (
            panel.x0,
            panel.x1,
            projection.x_gap_fractions(),
            projection.x_reversed(),
        )
    };
    let mut cursor = start.min(end).max(min);
    let limit = start.max(end).min(max);
    let point = |p| {
        if value_side == 0 {
            Point2D::new(along, p)
        } else {
            Point2D::new(p, along)
        }
    };
    let first = segments.len();
    let mut emit = |lo, hi| -> Result<()> {
        if lo < hi {
            reserve_source(segments, 1)?;
            let points = if start < end { [lo, hi] } else { [hi, lo] };
            segments.push(points.map(point));
        }
        Ok(())
    };
    for i in 0..gaps.len() {
        if cursor >= limit {
            break;
        }
        let (low, high) = if reversed {
            let (a, b) = gaps[gaps.len() - 1 - i];
            (1. - b, 1. - a)
        } else {
            gaps[i]
        };
        emit(cursor, limit.min(min + low * (max - min)))?;
        cursor = cursor.max(min + high * (max - min));
    }
    emit(cursor, limit)?;
    if start > end {
        segments[first..].reverse();
    }
    Ok(())
}

pub(super) struct TickLayout<'a> {
    pub(super) marks: &'a TickMarks,
    pub(super) role: ElementRole,
    pub(super) ranges: [Option<(f64, f64)>; 2],
    pub(super) expand: [bool; 2],
}

impl TickLayout<'_> {
    pub(super) fn measure(
        self,
        chart: &PlotDescription,
        context: &crate::spec::PlotMeasureContext<'_, '_>,
        theme: &crate::text::TextRequestContext<'_, '_>,
        layout: &crate::layout::Layout,
        mut project: impl FnMut(&mut Vec<[Point2D; 2]>, usize, f64) -> Result<()>,
    ) -> std::result::Result<
        crate::layout::interior::MeasuredCoordinateMarks,
        crate::layout::fit::PlanError,
    > {
        use crate::layout::interior::{
            automatic_absolute_ink_expansions, MarkPayload, MeasuredCoordinateMarks,
            SelectedMarkPlan,
        };
        let reg = context.registered;
        let colors = self.marks.resolved_colors(
            reg.categorical.as_ref().ok_or_else(|| {
                Error::Render("tick marks require prepared categorical colors".into())
            })?,
            theme,
            context.operation,
        )?;
        let projection = &layout.projection;
        let clip = projection.panel_box();
        let mut items = Vec::new();
        let mut segments = Vec::new();
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        let mut full = crate::render::geometry::GeometrySnapshot::new();
        if chart.primary_present_spec() && chart.primary_visible_spec() {
            let styles = self.marks.styles(&colors, theme)?;
            reserve_source(&mut items, self.marks.records.len())?;
            reserve_source(&mut segments, self.marks.records.len())?;
            for (index, record) in self.marks.records.iter().enumerate() {
                crate::operation::check()?;
                let first = segments.len();
                project(&mut segments, index, record.value)?;
                if first == segments.len() {
                    continue;
                }
                let row = record.line_alpha.slot;
                let style = styles.line(record);
                for piece in &segments[first..] {
                    geometry.line(piece, &style, Some(clip))?;
                    full.line(piece, &style, None)?;
                }
                items.push(DrawnTick {
                    row_slot: row,
                    row_id: chart.source_row_map().and_then(|sr| sr.get(row)),
                    group_key: crate::elements::ops::primary_row_group_key(chart, row),
                    segments: first..segments.len(),
                    style,
                });
            }
        }
        let domain_expansions = if let Some(ink) = full
            .bounds()
            .iter()
            .copied()
            .reduce(crate::render::geometry::GeometryBox::union)
        {
            let expand = [0, 1].map(|side| {
                self.expand[side]
                    && reg.raw_windows()[side].is_none()
                    && reg.axes.groups(side).is_none()
            });
            automatic_absolute_ink_expansions(
                [0, 1].map(|i| {
                    self.ranges[i].unwrap_or([projection.x_range(), projection.y_range()][i])
                }),
                projection,
                ink,
                expand,
                context.fit_scope(),
            )?
        } else {
            [None, None]
        };
        Ok(MeasuredCoordinateMarks::new(
            crate::data::source::source_arc(SelectedMarkPlan {
                payload: MarkPayload::Ticks(TickPayload {
                    clip,
                    role: self.role,
                    segments,
                    items,
                    domain_expansions,
                }),
                geometry,
            })?,
        ))
    }
}
