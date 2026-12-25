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
use crate::data::category::CategoryKey;
use crate::data::{AxisValues, DataDomainInfo, PlotData, SourceMembers};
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
    hue: Option<usize>,
    line_alpha: ObservationAlpha,
}

#[derive(Debug)]
pub(crate) struct PreparedRugplot {
    records: Vec<RugRecord>,
    hue_levels: Vec<String>,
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

        let mut hue_levels: Vec<String> = Vec::new();
        let mut hue_index_by_level: HashMap<String, usize> = HashMap::new();
        let mut hues_out = Vec::new();
        let mut row_hues: Option<Vec<usize>> = None;

        if let Some(hue_col) = chart.hue_col() {
            let hues = crate::data::strict_strings(data, hue_col, "rugplot")?;
            let mut indices = Vec::new();
            crate::data::source::reserve_source(&mut indices, count)?;
            for label in hues {
                let idx = if let Some(&existing) = hue_index_by_level.get(&label) {
                    existing
                } else {
                    let idx = hue_levels.len();
                    let copied = crate::data::source::copy_source_string(&label)?;
                    hue_index_by_level.insert(copied.clone(), idx);
                    crate::data::source::reserve_source(&mut hue_levels, 1)?;
                    hue_levels.push(copied);
                    idx
                };
                indices.push(idx);
            }
            if let Some(source) = chart.legend_hue_values() {
                crate::data::source::reserve_source(&mut hues_out, hue_levels.len())?;
                let field = source.raw_field();
                for label in &hue_levels {
                    hues_out.push(CategoryKey::from_raw(
                        field.clone(),
                        source.raw_category(label)?,
                    ));
                }
            }
            row_hues = Some(indices);
        }

        let mut records = Vec::new();
        crate::data::source::reserve_source(&mut records, count)?;
        for row in 0..count {
            crate::operation::check()?;
            let line_alpha = ObservationAlpha::resolve(data, &line_alpha_spec, row)?;
            records.push(RugRecord {
                row: line_alpha.slot,
                value: resolved[row],
                hue: row_hues.as_ref().map(|h| h[row]),
                line_alpha,
            });
        }

        chart.validate_categorical_colors(hue_levels.iter().map(String::as_str))?;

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
                records,
                hue_levels,
                side,
                baseline,
                ranges,
            },
            ranges,
            cat_pair,
            hues_out,
        ))
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        self.records.len() as u128
    }

    pub(crate) fn color_keys(&self) -> impl Iterator<Item = &str> {
        self.hue_levels.iter().map(String::as_str)
    }

    pub(crate) fn alpha_guide(
        &self,
        _chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> Result<(), Error> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let stroke_style = rug_base_line_style(theme, None);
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
            crate::data::source::collect_source(
                self.hue_levels
                    .iter()
                    .map(|label| crate::data::source::copy_source_string(label)),
            )?
        };
        binding.resolve(keys.iter().map(String::as_str), theme, resources)
    }

    pub(crate) fn group_order(
        &self,
        binding: &crate::orchestrator::registration::CategoricalBinding,
    ) -> Result<Vec<usize>, Error> {
        if let Some(global) = binding.parent.as_deref() {
            let mut order = Vec::new();
            crate::data::source::reserve_source(&mut order, self.hue_levels.len())?;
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
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let colors = self.resolved_colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        if chart.hue_col().is_some() {
            crate::data::source::reserve_source(&mut entries, order.len())?;
            for &idx in order {
                let Some(label) = self.hue_levels.get(idx).map(String::as_str) else {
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
    let count = prepared.primary_mark_count();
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
    value_domain: Option<std::sync::Arc<DataDomainInfo>>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl RugplotPayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        with_clip(backend, self.clip, |backend| {
            for item in &self.items {
                let mut tag = PrimaryMarkTag::role(ElementRole::Rug)
                    .with_row(item.row_slot, item.row_id)
                    .with_group(item.group_key.clone());
                if let Some(domain) = &self.value_domain {
                    let members = SourceMembers::from_domains(&[domain.as_ref()], [item.row_slot])?;
                    tag = tag.with_source_members(crate::data::source::source_arc(members)?);
                }
                with_mark_tag(backend, &tag, |b| b.draw_line(&item.points, &item.style))?;
            }
            Ok(())
        })
    }
}

/// Resolve the installed `DataRole::Value` domain once per primary occurrence for picking.
/// Overlaid rugplots leave this `None` so `PrimaryOverrideBackend` resolves the added-layer owner.
fn picked_value_domain(
    context: &PlotMeasureContext<'_, '_>,
) -> Result<Option<std::sync::Arc<DataDomainInfo>>, Error> {
    let registered = context.registered;
    if context.operation.pick_collector.is_none()
        || !registered.source.primary_present_spec()
        || registered.scope.numeric_owner.layer_slot != crate::elements::LayerSlot::Primary
    {
        return Ok(None);
    }
    let owner = crate::orchestrator::science::primary(registered, &registered.scope.panel_path())?;
    let inputs = registered.source.primary_layer_data(&owner.declaration());
    let value = crate::data::select_value(&inputs, crate::data::DataRole::Value.into())?;
    let [domain] = value.info().domains() else {
        return Err(Error::Render(
            "rugplot value input has no unique member domain".into(),
        ));
    };
    Ok(Some(crate::data::source::source_arc(domain.clone())?))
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

#[expect(
    clippy::too_many_lines,
    reason = "projects rug segments, resolves optional picking domain, and computes ink expansions together"
)]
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
    let total = usize::try_from(prepared.primary_mark_count())
        .map_err(|_| Error::Render("Rugplot mark count exceeds storage".into()))?;
    crate::data::source::reserve_source(&mut items, total)?;

    let value_domain = picked_value_domain(context)?;

    if visible && length_fraction > 0.0 {
        let mut hue_styles = Vec::new();
        crate::data::source::reserve_source(&mut hue_styles, prepared.hue_levels.len())?;
        for label in &prepared.hue_levels {
            let rgb = colors.color(label)?;
            hue_styles.push(rug_base_line_style(theme, Some(rgb)));
        }
        let default_line = rug_base_line_style(theme, None);
        for record in &prepared.records {
            crate::operation::check()?;
            if let Some(points) = project_rug_segment(
                projection,
                prepared.side,
                prepared.baseline,
                record.value,
                length_fraction,
            )? {
                let base_line = record
                    .hue
                    .and_then(|idx| hue_styles.get(idx))
                    .unwrap_or(&default_line);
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
                value_domain,
                domain_expansions,
            }),
            geometry,
        })?,
    ))
}
