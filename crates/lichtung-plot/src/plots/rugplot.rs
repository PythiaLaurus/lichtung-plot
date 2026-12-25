//! Standalone one-dimensional marginal rugplot implementation.

#![expect(
    clippy::cast_precision_loss,
    reason = "validated row and category counts are converted to bounded plotting coordinates"
)]

use std::collections::HashMap;

use crate::alpha::{
    marks::{line_style, ObservationAlpha},
    AlphaTarget, AlphaUnitKind,
};
use crate::builder::PlotDescription;
use crate::coordinates::AxisSide;
use crate::data::category::{CategoryKey, RawCategory};
use crate::data::{AxisValues, PlotData};
use crate::decorations::legend::source::LineRole;
use crate::decorations::legend::GuideSourceKey;
use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
use crate::elements::ElementRole;
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::render::backend::{with_clip, Backend, LineStyle, Point2D};
use crate::spec::{PlotMeasureContext, RugBaseline};
use crate::theme::CategoryColors;
use crate::{Color, Error};

#[derive(Debug)]
struct RugRecord {
    row: usize,
    value: f64,
    line_alpha: ObservationAlpha,
}

#[derive(Debug)]
struct RugGroup {
    label: Option<String>,
    records: Vec<RugRecord>,
}

#[derive(Debug)]
pub(crate) struct PreparedRugplot {
    groups: Vec<RugGroup>,
    side: AxisSide,
    baseline: RugBaseline,
    pub(crate) ranges: [(f64, f64); 2],
}

fn axis_spec(chart: &PlotDescription, side: usize) -> &crate::layout::AuthoredAxisSpec {
    if side == 0 {
        chart.x_axis_spec()
    } else {
        chart.y_axis_spec()
    }
}

fn validate_scale_domain(
    scale: &crate::coordinates::AxisScale,
    value: f64,
    role: &str,
) -> Result<(), Error> {
    scale
        .forward(value)
        .map_err(|err| Error::Data(format!("rugplot {role}: {err}").into()))?;
    Ok(())
}

pub(crate) fn value_axis_index(side: AxisSide) -> usize {
    match side {
        AxisSide::Bottom | AxisSide::Top => 0,
        AxisSide::Left | AxisSide::Right => 1,
    }
}

pub(crate) fn validate_rug_length(
    length: Option<&crate::theme::RelativeSpacing>,
) -> Result<(), Error> {
    if let Some(spacing) = length {
        let fraction = spacing.as_f64();
        if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
            return Err(Error::Data(
                format!("rugplot length must be within [0, 1], got {fraction}").into(),
            ));
        }
    }
    Ok(())
}

type PreparedRugplotResult = (
    PreparedRugplot,
    [(f64, f64); 2],
    [Option<Vec<String>>; 2],
    Vec<CategoryKey>,
);

impl PreparedRugplot {
    #[expect(
        clippy::too_many_lines,
        reason = "validates observations, axis scale, optional baseline, grouping and ranges together"
    )]
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        facet_conditions: Option<&[String]>,
    ) -> Result<PreparedRugplotResult, Error> {
        data.validate_row_source()?;
        let PlotInput::Rugplot { values, side } = chart.input_ref() else {
            return Err(Error::Render("rugplot: mismatched plot input".into()));
        };
        let side = *side;
        let baseline = chart.rug_baseline_spec();
        baseline.validate()?;
        validate_rug_length(chart.rug_length_spec())?;

        let count = data.height();
        if count == 0 {
            return Err(Error::Data("rugplot: no rows".into()));
        }
        crate::geometry::validate_rug_count(count)?;

        let value_side = value_axis_index(side);
        let perp_side = 1 - value_side;
        let val_col = if value_side == 0 {
            chart.x_col()
        } else {
            chart.y_col()
        }
        .ok_or_else(|| Error::Data("rugplot: value column not set".into()))?;

        if let RugBaseline::Coordinate(coord) = baseline {
            validate_scale_domain(&axis_spec(chart, perp_side).scale, coord, "baseline")?;
        }

        let mut categories: Option<Vec<String>> = None;
        let mut resolved = Vec::new();
        crate::data::source::reserve_source(&mut resolved, count)?;

        let is_categorical = matches!(values, AxisValues::Category(_) | AxisValues::Keys(_));
        if is_categorical {
            let mut levels: Vec<String> = Vec::new();
            let mut index_by_level: HashMap<String, usize> = HashMap::new();
            if let Some(shared) = facet_conditions {
                crate::data::source::reserve_source(&mut levels, shared.len())?;
                for level in shared {
                    if !index_by_level.contains_key(level.as_str()) {
                        let idx = levels.len();
                        let copied = crate::data::source::copy_source_string(level)?;
                        index_by_level.insert(copied.clone(), idx);
                        levels.push(copied);
                    }
                }
            }
            for row in 0..count {
                crate::operation::check()?;
                let parent_slot = data.row_index(row);
                let label = match values {
                    AxisValues::Category(cat) => crate::data::strict_category_at(
                        cat,
                        parent_slot,
                        data.source_row(row),
                        "rugplot value",
                    )?
                    .to_owned(),
                    AxisValues::Keys(keys) => {
                        let key = keys.get(parent_slot).flatten().ok_or_else(|| {
                            Error::Data(
                                format!(
                                    "rugplot value contains null at source row {}",
                                    data.source_row(row)
                                )
                                .into(),
                            )
                        })?;
                        crate::labels::format_raw_key_identity(key)
                    }
                    _ => unreachable!("checked categorical"),
                };
                let idx = if let Some(&existing) = index_by_level.get(&label) {
                    existing
                } else {
                    let idx = levels.len();
                    let copied = crate::data::source::copy_source_string(&label)?;
                    index_by_level.insert(copied.clone(), idx);
                    levels.push(copied);
                    idx
                };
                resolved.push(idx as f64 + 0.5);
            }
            categories = Some(levels);
        } else {
            let raw_values = crate::data::strict_finite_f64(data, val_col, "rugplot value")?;
            let val_scale = &axis_spec(chart, value_side).scale;
            for (row, &val) in raw_values.iter().enumerate() {
                crate::operation::check()?;
                if !val.is_finite() {
                    return Err(Error::Data(
                        format!(
                            "rugplot value contains non-finite value at source row {}",
                            data.source_row(row)
                        )
                        .into(),
                    ));
                }
                validate_scale_domain(val_scale, val, "value")?;
                resolved.push(val);
            }
        }

        if let Some(group) = chart.legend_group_values() {
            if group.len() != chart.row_count() {
                return Err(Error::Data(
                    format!(
                        "rugplot: group has {} rows for {} observations",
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
                    "rugplot group",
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
        let make_record = |row: usize| -> Result<RugRecord, Error> {
            let line_alpha = ObservationAlpha::resolve(data, &line_alpha_spec, row)?;
            Ok(RugRecord {
                row: line_alpha.slot,
                value: resolved[row],
                line_alpha,
            })
        };

        let mut groups = Vec::new();
        let mut hues_out = Vec::new();
        if let Some(hue_col) = chart.hue_col() {
            let hue_field = chart.legend_hue_values().map_or_else(
                || crate::data::category::RawField::new(hue_col),
                |values| crate::data::category::RawField::new(values.name()),
            )?;
            let hues = crate::data::strict_strings(data, hue_col, "rugplot")?;
            let by_hue =
                crate::elements::ops::grouped_indices(count, None, |row| Some(hues[row].as_str()))?;
            crate::data::source::reserve_source(&mut groups, by_hue.len())?;
            crate::data::source::reserve_source(&mut hues_out, by_hue.len())?;
            for (indices, label) in by_hue {
                let records =
                    crate::data::source::collect_source(indices.into_iter().map(make_record))?;
                let copied = label
                    .map(crate::data::source::copy_source_string)
                    .transpose()?;
                if let Some(ref name) = copied {
                    hues_out.push(CategoryKey::from_raw(
                        hue_field.clone(),
                        RawCategory::new(name)?,
                    ));
                }
                groups.push(RugGroup {
                    label: copied,
                    records,
                });
            }
        } else {
            crate::data::source::reserve_source(&mut groups, 1)?;
            groups.push(RugGroup {
                label: None,
                records: crate::data::source::collect_source((0..count).map(make_record))?,
            });
        }

        chart.validate_categorical_colors(
            groups.iter().filter_map(|group| group.label.as_deref()),
        )?;

        let value_range = if let Some(ref levels) = categories {
            (0.0, levels.len() as f64)
        } else {
            crate::data::min_max(resolved.iter().copied(), "rugplot value")?
        };
        let perp_range = match baseline {
            RugBaseline::Edge => (0.0, 1.0),
            RugBaseline::Coordinate(coord) => (0.0_f64.min(coord), 1.0_f64.max(coord)),
        };

        let (ranges, cat_pair) = if value_side == 0 {
            ([value_range, perp_range], [categories, None])
        } else {
            ([perp_range, value_range], [None, categories])
        };

        Ok((
            Self {
                groups,
                side,
                baseline,
                ranges,
            },
            ranges,
            cat_pair,
            hues_out,
        ))
    }

    pub(crate) fn checked_primary_mark_count(&self) -> Result<u128, Error> {
        self.groups.iter().try_fold(0_u128, |count, group| {
            count
                .checked_add(group.records.len() as u128)
                .ok_or_else(|| Error::Render("rugplot primary mark count overflowed".into()))
        })
    }

    pub(crate) fn color_keys(&self) -> impl Iterator<Item = &str> {
        self.groups
            .iter()
            .filter_map(|group| group.label.as_deref())
    }

    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<(), Error> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let stroke_style = rug_base_line_style(theme, None);
        for record in self.groups.iter().flat_map(|g| &g.records) {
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

    fn resolved_colors(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
    ) -> Result<std::sync::Arc<CategoryColors>, Error> {
        let keys = if let Some(global) = binding.parent.as_deref() {
            crate::data::source::collect_source(
                global.values().map(crate::data::source::copy_source_string),
            )?
        } else {
            let mut keys = Vec::new();
            crate::data::source::reserve_source(&mut keys, self.groups.len())?;
            for group in &self.groups {
                if let Some(label) = &group.label {
                    keys.push(crate::data::source::copy_source_string(label)?);
                }
            }
            keys
        };
        binding.resolve(keys.iter().map(String::as_str), theme, resources)
    }

    pub(crate) fn group_order(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
    ) -> Result<Vec<usize>, Error> {
        if let Some(global) = binding.parent.as_deref() {
            let mut order = Vec::new();
            crate::data::source::reserve_source(&mut order, self.groups.len())?;
            for key in global.values() {
                if let Some(idx) = self
                    .groups
                    .iter()
                    .position(|g| g.label.as_deref() == Some(key))
                {
                    order.push(idx);
                }
            }
            for (idx, group) in self.groups.iter().enumerate() {
                if group.label.is_none() || !order.contains(&idx) {
                    order.push(idx);
                }
            }
            Ok(order)
        } else {
            Ok((0..self.groups.len()).collect())
        }
    }

    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &PlotDescription,
        binding: &crate::orchestrator::registration::CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
        order: &[usize],
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let colors = self.resolved_colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        if chart.hue_col().is_some() {
            crate::data::source::reserve_source(&mut entries, order.len())?;
            for &idx in order {
                let Some(group) = self.groups.get(idx) else {
                    continue;
                };
                let Some(label) = group.label.as_deref() else {
                    continue;
                };
                let color = colors.color(label)?;
                let identity = chart.point_legend_identity(label)?;
                let entry = GuideSourceKey::hue_only(identity)?.with_line(
                    rug_base_line_style(theme, Some(color)),
                    LineRole::SeriesLine,
                );
                entries.push(entry);
            }
        }
        Ok(entries)
    }
}

pub(crate) fn rug_base_line_style(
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

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Rugplot(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Rugplot intrinsic requires root-prepared marks".into()))?;
    let count = prepared.checked_primary_mark_count()?;
    if count == 0 {
        return Err(Error::Render(
            "Rugplot has no retained primary marks".into(),
        ));
    }
    let stroke_w = crate::render::geometry::line_ink_width(&rug_base_line_style(theme, None))?;
    let reg = registered.expect("prepared Rugplot occurrence");
    let raw_windows = reg.raw_windows();
    let value_side = value_axis_index(prepared.side);

    let min_x = if value_side == 0 {
        if let Some(cats) = reg.axes.groups(0) {
            let n = cats.raw.len().max(1) as f64;
            stroke_w.max(1.0 / 1024.0) * n
        } else if raw_windows[0].is_none() {
            stroke_w
        } else {
            0.0
        }
    } else if raw_windows[0].is_none() {
        stroke_w
    } else {
        0.0
    };
    let min_y = if value_side == 1 {
        if let Some(cats) = reg.axes.groups(1) {
            let n = cats.raw.len().max(1) as f64;
            stroke_w.max(1.0 / 1024.0) * n
        } else if raw_windows[1].is_none() {
            stroke_w
        } else {
            0.0
        }
    } else if raw_windows[1].is_none() {
        stroke_w
    } else {
        0.0
    };
    Ok((min_x, min_y))
}

#[derive(Debug)]
struct DrawnRugItem {
    row_slot: usize,
    row_id: Option<usize>,
    group_key: Option<crate::data::GroupKey>,
    points: [Point2D; 2],
    style: LineStyle,
}

#[derive(Debug)]
pub(crate) struct RugplotPayload {
    clip: crate::layout::PixelRect,
    items: Vec<DrawnRugItem>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl RugplotPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        with_clip(backend, self.clip, |backend| {
            for item in &self.items {
                let tag = PrimaryMarkTag::role(ElementRole::Rug)
                    .with_row(item.row_slot, item.row_id)
                    .with_group(item.group_key.clone());
                with_mark_tag(backend, &tag, |b| b.draw_line(&item.points, &item.style))?;
            }
            Ok(())
        })
    }
}

fn project_rug_segment(
    projection: &crate::layout::Projection,
    side: AxisSide,
    baseline: RugBaseline,
    value: f64,
    length_fraction: f64,
) -> Result<Option<[Point2D; 2]>, Error> {
    if length_fraction <= 0.0 {
        return Ok(None);
    }
    let panel = projection.panel_box();
    match side {
        AxisSide::Bottom | AxisSide::Top => {
            if projection
                .x_breaks()
                .iter()
                .any(|gap| gap.contains_open(value))
            {
                return Ok(None);
            }
            let len_px = length_fraction * panel.height();
            if len_px <= 0.0 || !len_px.is_finite() {
                return Ok(None);
            }
            let (x_px, base_y_px) = match baseline {
                RugBaseline::Edge => {
                    let y_anchor = projection.y_range().0;
                    let (x_px, _) = projection.try_project(value, y_anchor)?;
                    let y_px = match side {
                        AxisSide::Bottom => panel.y1,
                        AxisSide::Top => panel.y0,
                        _ => unreachable!(),
                    };
                    (x_px, y_px)
                }
                RugBaseline::Coordinate(coord) => {
                    if projection
                        .y_breaks()
                        .iter()
                        .any(|gap| gap.contains_open(coord))
                    {
                        return Ok(None);
                    }
                    projection.try_project(value, coord)?
                }
            };
            let tip_y_px = match side {
                AxisSide::Bottom => base_y_px - len_px,
                AxisSide::Top => base_y_px + len_px,
                _ => unreachable!(),
            };
            Ok(Some([
                Point2D::new(x_px, base_y_px),
                Point2D::new(x_px, tip_y_px),
            ]))
        }
        AxisSide::Left | AxisSide::Right => {
            if projection
                .y_breaks()
                .iter()
                .any(|gap| gap.contains_open(value))
            {
                return Ok(None);
            }
            let len_px = length_fraction * panel.width();
            if len_px <= 0.0 || !len_px.is_finite() {
                return Ok(None);
            }
            let (base_x_px, y_px) = match baseline {
                RugBaseline::Edge => {
                    let x_anchor = projection.x_range().0;
                    let (_, y_px) = projection.try_project(x_anchor, value)?;
                    let x_px = match side {
                        AxisSide::Left => panel.x0,
                        AxisSide::Right => panel.x1,
                        _ => unreachable!(),
                    };
                    (x_px, y_px)
                }
                RugBaseline::Coordinate(coord) => {
                    if projection
                        .x_breaks()
                        .iter()
                        .any(|gap| gap.contains_open(coord))
                    {
                        return Ok(None);
                    }
                    projection.try_project(coord, value)?
                }
            };
            let tip_x_px = match side {
                AxisSide::Left => base_x_px + len_px,
                AxisSide::Right => base_x_px - len_px,
                _ => unreachable!(),
            };
            Ok(Some([
                Point2D::new(base_x_px, y_px),
                Point2D::new(tip_x_px, y_px),
            ]))
        }
    }
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let reg = context.registered;
    let crate::orchestrator::registration::FamilyRef::Rugplot(prepared) = reg.family.as_ref()
    else {
        return Err(
            Error::Render("Rugplot measurement requires root-prepared marks".into()).into(),
        );
    };
    let theme = request;
    let colors = prepared.resolved_colors(
        reg.categorical
            .as_ref()
            .ok_or_else(|| Error::Render("Rugplot requires prepared categorical colors".into()))?,
        theme,
        context.operation,
    )?;

    let length_fraction = chart.rug_length_spec().map_or_else(
        || theme.marks.get_extents().get_sampled_rug_height().as_f64(),
        crate::theme::RelativeSpacing::as_f64,
    );
    if !length_fraction.is_finite() || !(0.0..=1.0).contains(&length_fraction) {
        return Err(Error::Data(
            format!("rugplot length must be within [0, 1], got {length_fraction}").into(),
        )
        .into());
    }

    let visible = chart.primary_present_spec() && chart.primary_visible_spec();
    let clip = layout.projection.panel_box();
    let projection = &layout.projection;

    let mut items = Vec::new();
    let total = usize::try_from(prepared.checked_primary_mark_count()?)
        .map_err(|_| Error::Render("Rugplot mark count exceeds storage".into()))?;
    crate::data::source::reserve_source(&mut items, total)?;

    if visible && length_fraction > 0.0 {
        for group in &prepared.groups {
            let group_rgb = match group.label.as_deref() {
                Some(label) => Some(colors.color(label)?),
                None => None,
            };
            let base_line = rug_base_line_style(theme, group_rgb);
            for record in &group.records {
                crate::operation::check()?;
                if let Some(points) = project_rug_segment(
                    projection,
                    prepared.side,
                    prepared.baseline,
                    record.value,
                    length_fraction,
                )? {
                    items.push(DrawnRugItem {
                        row_slot: record.row,
                        row_id: chart.source_row_map().and_then(|sr| sr.get(record.row)),
                        group_key: crate::elements::ops::primary_row_group_key(chart, record.row),
                        points,
                        style: line_style(record.line_alpha.value, base_line.clone()),
                    });
                }
            }
        }
    }

    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut full = crate::render::geometry::GeometrySnapshot::new();
    for item in &items {
        geometry.line(&item.points, &item.style, Some(clip))?;
        full.line(&item.points, &item.style, None)?;
    }

    let value_side = value_axis_index(prepared.side);
    let domain_expansions = if let Some(ink) = full
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let mut expand = [false, false];
        expand[value_side] =
            reg.raw_windows()[value_side].is_none() && reg.axes.groups(value_side).is_none();
        crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.ranges,
            &layout.projection,
            ink,
            expand,
            context.fit_scope(),
        )?
    } else {
        [None, None]
    };

    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Rugplot(RugplotPayload {
                clip,
                items,
                domain_expansions,
            }),
            geometry,
        })?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordinates::{AxisInterval, AxisScale, AxisSide};
    use crate::data::{DataRole, DateValues, SourceRows};
    use crate::elements::{ElementEdit, ElementQuery, ElementRole};
    use crate::layout::FacetSpec;
    use crate::output::Format;
    use crate::plots::PlotKind;
    use crate::recipe::{PlotRecipeScope, Recipe};
    use crate::theme::RelativeSpacing;
    use crate::units::Unit;
    use crate::{Canvas, CategoryValues, NumericValues, Plot};

    fn line_count(drawn: &crate::elements::DrawnElement) -> usize {
        drawn
            .ops
            .iter()
            .filter(|op| matches!(op, crate::orchestrator::elements_draw::DrawOp::Path(_)))
            .count()
    }

    fn rug_ref(plot: &Plot<crate::kind::Rugplot>) -> crate::elements::ElementRef {
        let roots = plot.elements(ElementQuery::root()).unwrap();
        assert!(!roots.is_empty());
        let refs = plot
            .elements(ElementQuery::children(&roots[0]).role(ElementRole::Rug))
            .unwrap();
        assert_eq!(refs.len(), 1);
        refs.into_iter().next().unwrap()
    }

    #[test]
    fn per_observation_ticks_preserve_duplicates_order_and_source_rows() {
        let values = NumericValues::new("x", [1.0, 2.0, 2.0, 4.0]);
        let rows = SourceRows::new([101, 202, 303, 404]).unwrap();
        let plot = Plot::rugplot(values).source_rows(rows);

        assert_eq!(plot.kind(), PlotKind::Rugplot);
        assert_eq!(plot.get_side(), AxisSide::Bottom);
        assert_eq!(plot.get_length(), None);
        assert_eq!(plot.get_baseline(), RugBaseline::Edge);

        let roles = plot.data_roles().unwrap();
        assert!(roles.iter().any(|r| r.role() == Some(DataRole::Value)));
        let bound = plot.data(DataRole::Value).unwrap();
        assert!(bound.numeric().is_ok());

        let rref = rug_ref(&plot);
        let out = plot.render().unwrap();
        let svg = String::from_utf8(out.encode(Format::svg()).unwrap().to_vec()).unwrap();
        assert!(svg.contains("<svg"));

        let drawn = out.drawn_element(&rref).unwrap();
        assert!(!drawn.is_empty());
        assert_eq!(
            line_count(&drawn),
            4,
            "duplicate observations must each emit one tick segment"
        );
        for id in [101, 202, 303, 404] {
            let member = out.drawn_element(&rref.clone().row_id(id)).unwrap();
            assert_eq!(
                line_count(&member),
                1,
                "each SourceRows ID must address one tick"
            );
        }
    }

    #[test]
    fn edges_length_baseline_and_counterexamples() {
        for side in [
            AxisSide::Bottom,
            AxisSide::Top,
            AxisSide::Left,
            AxisSide::Right,
        ] {
            let plot = Plot::rugplot(NumericValues::new("v", [0.0, 5.0, 10.0]))
                .side(side)
                .length(RelativeSpacing::new(0.08).unwrap())
                .baseline(RugBaseline::Coordinate(0.25));
            assert_eq!(plot.get_side(), side);
            assert_eq!(
                plot.get_length(),
                Some(&RelativeSpacing::new(0.08).unwrap())
            );
            assert_eq!(plot.get_baseline(), RugBaseline::Coordinate(0.25));
            let rref = rug_ref(&plot);
            let out = plot.render().unwrap();
            let drawn = out.drawn_element(&rref).unwrap();
            assert_eq!(line_count(&drawn), 3);
        }

        // Zero length emits no segments.
        let zero_plot = Plot::rugplot(NumericValues::new("v", [1.0, 2.0]))
            .length(RelativeSpacing::new(0.0).unwrap());
        let zero_ref = rug_ref(&zero_plot);
        let zero = zero_plot.render().unwrap();
        assert!(zero
            .drawn_element(&zero_ref)
            .map_or(true, |drawn| drawn.is_empty()));

        // Counterexample: length > 1.0 rejected.
        let bad_len = Plot::rugplot(NumericValues::new("v", [1.0, 2.0]))
            .length(RelativeSpacing::new(1.5).unwrap())
            .preflight();
        assert!(bad_len.is_err());

        // Counterexample: non-finite baseline rejected.
        let bad_base = Plot::rugplot(NumericValues::new("v", [1.0, 2.0]))
            .baseline(RugBaseline::Coordinate(f64::NAN))
            .preflight();
        assert!(bad_base.is_err());
    }

    #[test]
    fn categorical_temporal_units_log10_and_axis_breaks() {
        // Categorical value axis on Left edge.
        let cat_plot = Plot::rugplot(CategoryValues::new("group", ["A", "B", "A"]).unwrap())
            .side(AxisSide::Left);
        let cat_ref = rug_ref(&cat_plot);
        let cat = cat_plot.render().unwrap();
        assert_eq!(line_count(&cat.drawn_element(&cat_ref).unwrap()), 3);

        // Temporal value axis.
        let dates = DateValues::ymd("day", [(2025, 1, 1), (2025, 1, 5), (2025, 1, 10)]).unwrap();
        let temporal_plot = Plot::rugplot(dates);
        let temporal_ref = rug_ref(&temporal_plot);
        let temporal = temporal_plot.render().unwrap();
        assert_eq!(
            line_count(&temporal.drawn_element(&temporal_ref).unwrap()),
            3
        );

        // Unit conversion on value axis (m -> cm).
        let measured = NumericValues::new("length", [1.0, 2.0, 3.0]);
        let unit_plot = Plot::rugplot(measured)
            .x_unit(Unit::parse("m").unwrap())
            .unwrap()
            .x_target_unit(Unit::parse("cm").unwrap())
            .unwrap();
        let unit_ref = rug_ref(&unit_plot);
        let unit_out = unit_plot.render().unwrap();
        assert_eq!(line_count(&unit_out.drawn_element(&unit_ref).unwrap()), 3);

        // Log10 positive values render, non-positive value rejected.
        let good_log = Plot::rugplot(NumericValues::new("x", [1.0, 10.0, 100.0]))
            .x_scale(AxisScale::Log10)
            .render()
            .unwrap();
        assert!(!good_log.encode(Format::svg()).unwrap().is_empty());
        let bad_log = Plot::rugplot(NumericValues::new("x", [0.0, 1.0, 10.0]))
            .x_scale(AxisScale::Log10)
            .preflight();
        assert!(bad_log.is_err());

        // Axis break omits observation inside open gap while preserving surviving row IDs.
        let broken_plot = Plot::rugplot(NumericValues::new("x", [1.0, 5.0, 12.0]))
            .source_rows(SourceRows::new([10, 20, 30]).unwrap())
            .x_breaks([AxisInterval::open(3.0, 9.0).unwrap()])
            .unwrap();
        let broken_ref = rug_ref(&broken_plot);
        let broken = broken_plot.render().unwrap();
        assert_eq!(line_count(&broken.drawn_element(&broken_ref).unwrap()), 2);
        assert_eq!(
            line_count(
                &broken
                    .drawn_element(&broken_ref.clone().row_id(10))
                    .unwrap()
            ),
            1
        );
        assert_eq!(
            line_count(
                &broken
                    .drawn_element(&broken_ref.clone().row_id(30))
                    .unwrap()
            ),
            1
        );
        assert!(
            broken
                .drawn_element(&broken_ref.clone().row_id(20))
                .is_err()
                || broken
                    .drawn_element(&broken_ref.clone().row_id(20))
                    .unwrap()
                    .is_empty()
        );
    }

    #[test]
    fn non_contiguous_facets_preserve_original_source_rows_and_hue() {
        let plot = Plot::rugplot(NumericValues::new("v", [1.0, 10.0, 2.0, 20.0]))
            .hue(CategoryValues::new("arm", ["ctrl", "trt", "trt", "ctrl"]).unwrap())
            .source_rows(SourceRows::new([91, 700, 9001, 32]).unwrap())
            .facet(
                FacetSpec::wrap(
                    CategoryValues::new("panel", ["B", "A", "B", "A"]).unwrap(),
                    2,
                )
                .unwrap(),
            );
        let rref = rug_ref(&plot);
        let out = plot.render().unwrap();
        // Panel "B" has non-contiguous source rows 91 and 9001.
        let panel_b = crate::layout::PanelPath::root().facet(crate::layout::FacetCell::single("B"));
        let panel_a = crate::layout::PanelPath::root().facet(crate::layout::FacetCell::single("A"));
        assert_eq!(
            line_count(
                &out.drawn_element_in(&panel_b, &rref.clone().row_id(91))
                    .unwrap()
            ),
            1
        );
        assert_eq!(
            line_count(
                &out.drawn_element_in(&panel_b, &rref.clone().row_id(9001))
                    .unwrap()
            ),
            1
        );
        // Panel "A" has non-contiguous source rows 700 and 32.
        assert_eq!(
            line_count(
                &out.drawn_element_in(&panel_a, &rref.clone().row_id(700))
                    .unwrap()
            ),
            1
        );
        assert_eq!(
            line_count(
                &out.drawn_element_in(&panel_a, &rref.clone().row_id(32))
                    .unwrap()
            ),
            1
        );
    }

    #[test]
    fn element_addressing_editing_recipe_style_migration_layer_and_freeze() {
        let plot = Plot::rugplot(NumericValues::new("x", [1.0, 2.5, 4.0]))
            .side(AxisSide::Top)
            .length(RelativeSpacing::new(0.1).unwrap())
            .baseline(RugBaseline::Coordinate(0.8));

        // Element addressing & editing: line_width is distinct from length.
        let rref = rug_ref(&plot);
        let edited = plot
            .clone()
            .edit_elements(
                [rref.clone()],
                ElementEdit::line_color(crate::scales::ColorChannel::Fixed(Color::rgb(
                    200, 20, 40,
                ))),
            )
            .unwrap()
            .edit_elements([rref.clone()], ElementEdit::line_width(2.5).unwrap())
            .unwrap()
            .edit_elements(
                [rref],
                ElementEdit::line_alpha(crate::scales::AlphaEncoding::fixed(0.6).unwrap()),
            )
            .unwrap();
        assert_eq!(
            edited.get_length(),
            Some(&RelativeSpacing::new(0.1).unwrap())
        );
        let out = edited.render().unwrap();
        assert!(!out.encode(Format::svg()).unwrap().is_empty());
        assert!(!out.encode(Format::pdf()).unwrap().is_empty());
        assert!(!out.encode(Format::png()).unwrap().is_empty());

        // Recipe roundtrip (write + read + source rebinding) and template check.
        let dir = tempfile::tempdir().unwrap();
        let recipe_path = dir.path().join("rug.toml");
        let recipe = plot.get_recipe().unwrap();
        recipe.write(&recipe_path).unwrap();
        let toml = std::fs::read_to_string(&recipe_path).unwrap();
        assert!(toml.contains("kind = \"rugplot\""));
        assert!(toml.contains("rug_side = \"top\""));
        assert!(toml.contains("rug_length"));
        assert!(toml.contains("rug_baseline = 0.8"));
        let bindings = crate::recipe::Bindings::new()
            .bind("value", NumericValues::new("x", [1.5, 2.5, 3.5]))
            .unwrap();
        let reloaded = Recipe::read(&recipe_path).unwrap();
        let crate::recipe::RecipeFigure::Rugplot(rebuilt) = reloaded.build_with(&bindings).unwrap()
        else {
            panic!("expected Rugplot figure from rugplot recipe");
        };
        assert_eq!(rebuilt.kind(), PlotKind::Rugplot);
        assert_eq!(rebuilt.get_side(), AxisSide::Top);
        assert_eq!(
            rebuilt.get_length(),
            Some(&RelativeSpacing::new(0.1).unwrap())
        );
        assert_eq!(rebuilt.get_baseline(), RugBaseline::Coordinate(0.8));
        assert!(!rebuilt
            .render()
            .unwrap()
            .encode(Format::svg())
            .unwrap()
            .is_empty());
        assert!(Recipe::template("rugplot").unwrap().contains("rugplot"));
        assert!(Recipe::template("rugplot_style")
            .unwrap()
            .contains("rugplot"));

        // Style migration preserves rug_side, rug_length, rug_baseline.
        let style = plot.get_recipe_with_scope(PlotRecipeScope::Style).unwrap();
        let target = Plot::rugplot(NumericValues::new("x", [10.0, 20.0]))
            .apply_style(&style)
            .unwrap();
        assert_eq!(target.get_side(), AxisSide::Top);
        assert_eq!(
            target.get_length(),
            Some(&RelativeSpacing::new(0.1).unwrap())
        );
        assert_eq!(target.get_baseline(), RugBaseline::Coordinate(0.8));

        // Composition (Canvas grid + scientific overlay layer + freeze into Drawing).
        let layered = Plot::scatter(
            NumericValues::new("x", [1.0, 2.0, 3.0]),
            NumericValues::new("y", [10.0, 20.0, 15.0]),
        )
        .overlay(Plot::rugplot(NumericValues::new("x", [1.0, 2.0, 3.0])).side(AxisSide::Bottom))
        .unwrap();
        let grid = Canvas::grid(1, 2)
            .unwrap()
            .panel(0, 0, layered)
            .unwrap()
            .panel(0, 1, plot.into_drawing())
            .unwrap();
        let grid_out = grid.render().unwrap();
        assert!(!grid_out.encode(Format::svg()).unwrap().is_empty());
    }
}
