//! Constrained horizontal bar payloads from retained scientific preparation.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]

use crate::Error;

use crate::builder::PlotDescription;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::{Layout, PhysicalTextAlignment, PixelRect, Projection, ResolvedTextPlan};
use crate::plots::bar_data::{self, BarMode, PreparedBarSignificance, PreparedBars};
use crate::render::backend::{PlacedText, Point2D, TextAnchor};
use crate::spec::PlotMeasureContext;

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let theme = request;

    let mode = bar_data::mode(chart);
    let prepared = bar_data::retained(Some(context.family()?))?;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let series = &prepared.series;
    let binding = context
        .registered
        .categorical
        .as_ref()
        .expect("prepared color binding");
    let categories = &context
        .registered
        .axes
        .groups(1)
        .expect("prepared Bar categories")
        .raw;
    let entities = bar_data::prepare_entities(
        chart,
        context.registered,
        prepared,
        true,
        &layout.projection,
    )?;
    let centers = bar_data::geometry::measured_centers(prepared, &entities)?;
    let entity_center = |category, series| centers.get(&(category, series)).copied();
    let significance_center = |mark: &PreparedBarSignificance| -> f64 {
        entity_center(mark.category_index, mark.series_index)
            .unwrap_or(mark.category_index as f64 + 0.5)
    };
    let (colors, accents) = bar_data::resolved_colors(
        chart,
        &context.registered.axes,
        binding,
        theme,
        data.source_resources(),
    )?;
    let _y_count = categories.len() as f64;
    let panel_box = context.assignment.local.body;
    let attached = bar_data::BarSignificance::new(chart, theme, true)?;
    let mut attached_label_plans = bar_data::attached_significance_text_plans(
        context,
        request,
        &prepared.significance,
        &attached.appearance.label,
        |mark| {
            if mark.positive {
                PhysicalTextAlignment::Start
            } else {
                PhysicalTextAlignment::End
            }
        },
        "horizontal bar attached significance label",
        attached.appearance.exact_override,
    )?;
    let base_x_range = layout.projection.x_range();
    let mark_range = range_for_bar_marks(
        context.registered,
        prepared,
        panel_box,
        base_x_range,
        &attached_label_plans,
        &attached,
    )?;
    let anchor_count = series.len().max(1);
    let mut rendered_maxima =
        crate::data::source::collect_source((0..categories.len()).map(|_| {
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
        rendered_maxima[point.category_index][point.series_index.unwrap_or(0)] =
            rendered_maxima[point.category_index][point.series_index.unwrap_or(0)].max(point.value);
    }
    let value_per_pixel = (base_x_range.1 - base_x_range.0) / panel_box.width();
    for point in &prepared.points {
        let clearance = point.value + f64::from(point.style.radius) * value_per_pixel;
        rendered_maxima[point.category_index][point.series_index.unwrap_or(0)] =
            rendered_maxima[point.category_index][point.series_index.unwrap_or(0)].max(clearance);
    }
    for (mark, text_plan) in prepared
        .significance
        .iter()
        .zip(&attached_label_plans)
        .filter(|(mark, _)| mark.positive)
    {
        let width = text_plan.width();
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
    if mode == BarMode::Stacked {
        for maxima in &mut rendered_maxima {
            let maximum = maxima.iter().copied().fold(0.0_f64, f64::max);
            maxima.fill(maximum);
        }
    }
    let significance = crate::significance::plan_horizontal(
        context.registered,
        context.registered.significance_annotations(),
        categories,
        series,
        &rendered_maxima,
        crate::significance::GroupAnchors::Bars(&entity_center),
        base_x_range,
        &layout.projection,
        mode == BarMode::Stacked,
        theme,
        context.fit_scope(),
    )?;
    let domain_expansion = bar_data::domain_expansion(
        base_x_range,
        mark_range,
        significance.y_range,
        crate::layout::interior::ClearanceAxis::X,
    )?;
    bar_data::validate_attached_text(
        &prepared.significance,
        &mut attached_label_plans,
        layout.projection.panel_box(),
        context.fit_scope(),
        true,
        domain_expansion.is_some(),
        |mark, plan| {
            let center = significance_center(mark);
            place_bar_significance(&attached, mark, plan, center, layout)
        },
    )?;

    let mut payload = bar_data::BarPayload {
        clip: layout.projection.panel_box(),
        domain_expansions: [domain_expansion, None],
        zero: None,
        zero_style: theme
            .marks
            .get_strokes()
            .get_references()
            .get_bar_zero()
            .backend_style(),
        members: prepared.pick_members(context)?,
        bars: Vec::new(),
        text: Vec::new(),
        points: Vec::new(),
    };
    crate::data::source::reserve_source(&mut payload.bars, prepared.bars.len())?;
    crate::data::source::reserve_source(&mut payload.text, prepared.significance.len())?;
    crate::data::source::reserve_source(&mut payload.points, prepared.points.len())?;
    if chart.zero_line_visible() && base_x_range.0 <= 0.0 && base_x_range.1 >= 0.0 {
        let panel = layout.projection.panel_box();
        let (x, _) = layout.projection.project(0.0, 0.5);
        payload.zero = Some([Point2D::new(x, panel.y0), Point2D::new(x, panel.y1)]);
    }
    for (bar, entity) in prepared.bars.iter().zip(&entities) {
        let (left, right, center) =
            if let Some(width) = crate::elements::primary_emit::resolve_bar_width_override(chart) {
                bar_data::aligned_edges(entity.anchor, width, chart.bar_align_spec())
            } else {
                (entity.left, entity.right, entity.center)
            };
        let (color, slot) =
            bar_data::bar_color_and_slot(chart, categories, bar, &colors, &accents)?;
        let projection = layout.projection.for_mark_slot(bar.category_index);
        let polygon = project_bar(
            &projection,
            left,
            right,
            entity.start,
            entity.end,
            entity.nonzero,
        )?;
        payload.bars.push(bar_data::BarShape {
            group: bar
                .hue_key
                .as_ref()
                .map(|key| crate::data::GroupKey::single(key.raw_key().clone())),
            observation: bar.observation(chart, data),
            data_position: bar_data::bar_pick_data_position(chart, data, bar, entity.end),
            polygon,
            interval_style: crate::alpha::marks::line_style(
                bar.line_alpha,
                theme
                    .marks
                    .get_strokes()
                    .get_summaries()
                    .get_uncertainty()
                    .backend_style(),
            ),
            fill: crate::alpha::marks::fill_style(
                bar.fill_alpha,
                bar_data::bar_fill_style(
                    chart,
                    theme,
                    &colors,
                    color,
                    slot,
                    theme.known_panel_background(),
                )?,
            ),
            interval: entity
                .interval
                .map(|(lower, upper)| {
                    project_error_bar(
                        &projection,
                        lower,
                        upper,
                        center,
                        (polygon[2].y - polygon[0].y).abs(),
                        theme
                            .marks
                            .get_extents()
                            .get_categories()
                            .get_uncertainty_cap_ratio()
                            .as_f64(),
                    )
                })
                .transpose()?,
        });
    }
    for (mark, text_plan) in prepared.significance.iter().zip(&attached_label_plans) {
        let index = context.registered.policy.significance_indices[mark.source_index];
        let center = significance_center(mark);
        payload.text.push((
            index,
            place_bar_significance(&attached, mark, text_plan, center, layout)?,
        ));
    }
    for point in &prepared.points {
        let y_center = entities[point.entity_index].center;
        let projected = layout
            .projection
            .for_mark_slot(point.category_index)
            .project(point.value, y_center);
        payload.points.push(bar_data::BarPointPayload {
            point: Point2D::new(projected.0, projected.1),
            style: point.style.clone(),
            layer_index: point.layer_index,
            row_index: point.row_index,
        });
    }
    payload.domain_expansions = bar_data::automatic_ink_expansions(
        context.registered,
        prepared,
        &payload,
        &layout.projection,
        context.fit_scope(),
    )?;
    let deferred =
        crate::data::source::collect_source(attached_label_plans.into_iter().map(|plan| {
            Ok(crate::layout::DeferredAnnotationTextPlan::from_resolved(
                plan,
            ))
        }))?;
    payload.retain(layout, significance, deferred, context, chart, prepared)
}

fn range_for_bar_marks(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    prepared: &PreparedBars,
    panel: PixelRect,
    range: (f64, f64),
    text_plans: &[ResolvedTextPlan],
    attached: &bar_data::BarSignificance,
) -> Result<(f64, f64), Error> {
    if prepared.significance.is_empty() || registered.raw_windows()[0].is_some() {
        return Ok(range);
    }
    let units_per_pixel = (range.1 - range.0) / panel.width();
    let mut extent = prepared.value_range;
    for (mark, text_plan) in prepared.significance.iter().zip(text_plans) {
        let width = text_plan.width();
        let clearance = attached.appearance.attached_reserve(width)? * units_per_pixel;
        if mark.positive {
            extent.1 = extent.1.max(mark.edge + clearance);
        } else {
            extent.0 = extent.0.min(mark.edge - clearance);
        }
    }
    if extent.0 >= range.0 && extent.1 <= range.1 {
        return Ok(range);
    }
    Ok((range.0.min(extent.0), range.1.max(extent.1)))
}

fn place_bar_significance(
    attached: &bar_data::BarSignificance,
    mark: &PreparedBarSignificance,
    text_plan: &ResolvedTextPlan,
    center: f64,
    layout: &Layout,
) -> Result<PlacedText, Error> {
    let gap = attached.appearance.gap_pixels()?;
    let (edge_x, y) = layout
        .projection
        .for_mark_slot(mark.category_index)
        .project(mark.edge, center);
    let (x, anchor) = if mark.positive {
        let x = edge_x + gap;
        (x, TextAnchor::Start)
    } else {
        let x = edge_x - gap;
        (x, TextAnchor::End)
    };
    PlacedText::middle(
        text_plan.clone(),
        Point2D::new(x.round(), y.round()),
        anchor,
        0.0,
    )
}

fn project_bar(
    proj: &Projection,
    lower: f64,
    upper: f64,
    start: f64,
    end: f64,
    nonzero: bool,
) -> Result<[Point2D; 4], Error> {
    let height = upper - lower;
    let y = (lower, upper);
    let (left, bottom) = proj.project(start, y.0);
    let (right, top) = proj.project(end, y.1);
    proj.validate_span(
        crate::layout::AxisSide::Bottom,
        (start, end),
        (left, right),
        nonzero,
        "horizontal bar polygon width",
    )?;
    proj.validate_span(
        crate::layout::AxisSide::Left,
        y,
        (bottom, top),
        height > 0.0,
        "horizontal bar polygon height",
    )?;
    Ok([
        Point2D::new(left, bottom),
        Point2D::new(right, bottom),
        Point2D::new(right, top),
        Point2D::new(left, top),
    ])
}

fn project_error_bar(
    proj: &Projection,
    lower: f64,
    upper: f64,
    y_center: f64,
    breadth_px: f64,
    cap_ratio: f64,
) -> Result<[[Point2D; 2]; 3], Error> {
    let (x_left, y_px) = proj.project(lower, y_center);
    let (x_right, _) = proj.project(upper, y_center);
    proj.validate_span(
        crate::layout::AxisSide::Bottom,
        (lower, upper),
        (x_left, x_right),
        lower < upper,
        "horizontal bar interval",
    )?;
    let cap_px = breadth_px * cap_ratio;
    Ok([
        [Point2D::new(x_left, y_px), Point2D::new(x_right, y_px)],
        [
            Point2D::new(x_left, y_px - cap_px),
            Point2D::new(x_left, y_px + cap_px),
        ],
        [
            Point2D::new(x_right, y_px - cap_px),
            Point2D::new(x_right, y_px + cap_px),
        ],
    ])
}
