//! Constrained vertical bar payloads from retained scientific preparation.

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
use crate::layout::{Layout, PhysicalTextAlignment, Projection, ResolvedTextPlan};
use crate::plots::bar_data::{self, BarMode, PreparedBarSignificance, PreparedBars};
use crate::render::backend::{PlacedText, Point2D, TextAnchor};
use crate::spec::PlotMeasureContext;

/// Measure the current vertical bar policy without a layout backend.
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
        .groups(0)
        .expect("prepared Bar categories")
        .raw;
    let entities = bar_data::prepare_entities(
        chart,
        context.registered,
        prepared,
        false,
        &layout.projection,
    )?;
    let centers = bar_data::geometry::measured_centers(prepared, &entities)?;
    let (colors, accents) = bar_data::resolved_colors(
        chart,
        &context.registered.axes,
        binding,
        theme,
        data.source_resources(),
    )?;
    let panel = context.assignment.local.body;
    let attached = bar_data::BarSignificance::new(chart, theme, false)?;
    let mut attached_label_plans = bar_data::attached_significance_text_plans(
        context,
        request,
        &prepared.significance,
        &attached.appearance.label,
        |_| PhysicalTextAlignment::Center,
        "bar attached significance label",
        attached.appearance.exact_override,
    )?;
    let base_y_range = layout.projection.y_range();
    let mark_range = range_for_bar_marks(
        context.registered,
        prepared,
        panel,
        base_y_range,
        &attached_label_plans,
        &attached,
    )?;
    let rendered_maxima = bar_data::comparison_maxima(
        prepared,
        categories.len(),
        mode,
        (base_y_range.1 - base_y_range.0) / panel.height(),
        &attached,
        &attached_label_plans,
        false,
    )?;
    let significance = crate::significance::plan_grouped(
        context.registered,
        context.registered.significance_annotations(),
        categories,
        series,
        &rendered_maxima,
        crate::significance::GroupAnchors::Bars(&centers),
        base_y_range,
        &layout.projection,
        mode == BarMode::Stacked,
        theme,
        context.fit_scope(),
    )?;
    let domain_expansion = bar_data::domain_expansion(
        base_y_range,
        mark_range,
        significance.y_range,
        crate::layout::interior::ClearanceAxis::Y,
    )?;
    bar_data::validate_attached_text(
        &prepared.significance,
        &mut attached_label_plans,
        layout.projection.panel_box(),
        context.fit_scope(),
        false,
        domain_expansion.is_some(),
        |mark, plan| {
            let center = centers.attached(mark, mode)?;
            place_bar_significance(&attached, mark, plan, center, layout)
        },
    )?;

    let mut payload = bar_data::BarPayload {
        clip: layout.projection.panel_box(),
        domain_expansions: [None, domain_expansion],
        zero: None,
        zero_style: theme
            .marks
            .get_strokes()
            .get_references()
            .get_bar_zero()
            .backend_style(),
        members: prepared.pick_members(context)?,
        bars: Vec::new(),
        bar_labels: Vec::new(),
        text: Vec::new(),
        points: Vec::new(),
    };
    crate::data::source::reserve_source(&mut payload.bars, prepared.bars.len())?;
    crate::data::source::reserve_source(&mut payload.text, prepared.significance.len())?;
    crate::data::source::reserve_source(&mut payload.points, prepared.points.len())?;
    let mut resolved_bar_colors = Vec::new();
    if prepared.bar_labels.is_some() {
        crate::data::source::reserve_source(&mut resolved_bar_colors, prepared.bars.len())?;
    }
    for (bar, entity) in prepared.bars.iter().zip(&entities) {
        let (left, right, center) = (entity.left, entity.right, entity.center);
        let (color, slot) =
            bar_data::bar_color_and_slot(chart, categories, bar, &colors, &accents)?;
        if prepared.bar_labels.is_some() {
            resolved_bar_colors.push(color);
        }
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
                        center,
                        (polygon[2].x - polygon[0].x).abs(),
                        lower,
                        upper,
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
        let center = centers.attached(mark, mode)?;
        payload.text.push((
            index,
            place_bar_significance(&attached, mark, text_plan, center, layout)?,
        ));
    }
    for point in &prepared.points {
        let x_center = centers.require(point.category_index, point.series_index)?;
        let projected = layout
            .projection
            .for_mark_slot(point.category_index)
            .project(x_center, point.value);
        payload.points.push(bar_data::BarPointPayload {
            point: Point2D::new(projected.0, projected.1),
            style: point.style.clone(),
            layer_index: point.layer_index,
            row_index: point.row_index,
        });
    }
    let (bar_labels, bar_label_deferred) = bar_data::labels::measure_bar_labels(
        chart,
        context,
        request,
        layout,
        prepared,
        &entities,
        &resolved_bar_colors,
        &payload.members,
        false,
    )?;
    payload.bar_labels = bar_labels;
    let label_expansions = bar_data::labels::automatic_label_domain_expansion(
        context.registered,
        &layout.projection,
        &payload.bar_labels,
        false,
    )?;
    payload.domain_expansions = crate::layout::interior::merge_mark_domain_expansions(
        bar_data::automatic_ink_expansions(
            context.registered,
            prepared,
            &payload,
            &layout.projection,
            context.fit_scope(),
        )?,
        label_expansions,
    );
    let mut deferred =
        crate::data::source::collect_source(attached_label_plans.into_iter().map(|plan| {
            Ok(crate::layout::DeferredAnnotationTextPlan::from_resolved(
                plan,
            ))
        }))?;
    deferred.extend(bar_label_deferred);
    payload.retain(layout, significance, deferred, context, chart, prepared)
}

fn range_for_bar_marks(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    prepared: &PreparedBars,
    panel: crate::layout::PixelRect,
    range: (f64, f64),
    text_plans: &[ResolvedTextPlan],
    attached: &bar_data::BarSignificance,
) -> Result<(f64, f64), Error> {
    if prepared.significance.is_empty() || registered.raw_windows()[1].is_some() {
        return Ok(range);
    }
    let units_per_pixel = (range.1 - range.0) / panel.height();
    let mut extent = prepared.value_range;
    for (mark, text_plan) in prepared.significance.iter().zip(text_plans) {
        let clearance = attached.appearance.attached_reserve(text_plan.height())? * units_per_pixel;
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
    let (x, edge_y) = layout
        .projection
        .for_mark_slot(mark.category_index)
        .project(center, mark.edge);
    let y = if mark.positive {
        edge_y + gap
    } else {
        edge_y - gap - text_plan.style.font_size
    };
    PlacedText::middle(
        text_plan.clone(),
        Point2D::new(x.round(), y.round()),
        TextAnchor::Middle,
        0.0,
    )
}

fn project_bar(
    proj: &Projection,
    left: f64,
    right: f64,
    start: f64,
    end: f64,
    nonzero: bool,
) -> Result<[Point2D; 4], Error> {
    let width = right - left;
    let x = (left, right);
    let (left, bottom) = proj.project(x.0, start);
    let (right, top) = proj.project(x.1, end);
    proj.validate_span(
        crate::layout::AxisSide::Bottom,
        x,
        (left, right),
        width > 0.0,
        "bar polygon width",
    )?;
    proj.validate_span(
        crate::layout::AxisSide::Left,
        (start, end),
        (bottom, top),
        nonzero,
        "bar polygon height",
    )?;
    Ok([
        Point2D::new(left, bottom),
        Point2D::new(left, top),
        Point2D::new(right, top),
        Point2D::new(right, bottom),
    ])
}

fn project_error_bar(
    proj: &Projection,
    x_center: f64,
    breadth_px: f64,
    lower: f64,
    upper: f64,
    cap_ratio: f64,
) -> Result<[[Point2D; 2]; 3], Error> {
    let (x_px, y_top_px) = proj.project(x_center, upper);
    let (_, y_bot_px) = proj.project(x_center, lower);
    proj.validate_span(
        crate::layout::AxisSide::Left,
        (lower, upper),
        (y_bot_px, y_top_px),
        lower < upper,
        "bar interval",
    )?;
    let cap_px = breadth_px * cap_ratio;
    Ok([
        [Point2D::new(x_px, y_top_px), Point2D::new(x_px, y_bot_px)],
        [
            Point2D::new(x_px - cap_px, y_top_px),
            Point2D::new(x_px + cap_px, y_top_px),
        ],
        [
            Point2D::new(x_px - cap_px, y_bot_px),
            Point2D::new(x_px + cap_px, y_bot_px),
        ],
    ])
}

#[cfg(test)]
mod tests {
    use crate::elements::{BarPointLayer, DrawnSelector, LayerSlot};
    use crate::plots::BarInput;
    use crate::{CategoryValues, NumericValues, Plot, Result};

    #[test]
    fn multiple_bar_point_layers_preserve_added_slot_and_row_attribution() -> Result<()> {
        let out = Plot::bar(
            CategoryValues::new("c", ["A", "B"])?,
            BarInput::estimates(NumericValues::new("v", [2.0, 3.0])),
        )
        .point_layer(BarPointLayer::new(
            CategoryValues::new("c", ["A"])?,
            NumericValues::new("v", [1.5]),
        ))
        .point_layer(BarPointLayer::new(
            CategoryValues::new("c", ["B", "B"])?,
            NumericValues::new("v", [1.0, 4.0]),
        ))
        .size(280, 200)
        .render()?;
        let bounds = |slot, row| -> Result<_> {
            Ok(out
                .select_drawn(
                    &DrawnSelector::new()
                        .slot(LayerSlot::Added(slot))
                        .row_slot(row),
                )?
                .ink_bounds()
                .unwrap())
        };
        let (slot0, slot1_low, slot1_high) = (bounds(0, 0)?, bounds(1, 0)?, bounds(1, 1)?);
        assert!(slot0.left() + slot0.width() < slot1_low.left());
        assert!(slot1_high.top() + slot1_high.height() < slot1_low.top());
        Ok(())
    }

    #[test]
    fn reattached_bar_points_keep_panel_visibility_and_recheck_crossed_cells() -> Result<()> {
        use crate::{
            elements::{ElementEdit, ElementQuery},
            layout::{FacetScales, FacetSpec, PanelPath},
        };
        let sites = CategoryValues::new("site", ["N", "S"])?;
        let make = |cols| -> Result<_> {
            Ok(Plot::bar(
                CategoryValues::new("category", ["a", "b"])?,
                BarInput::estimates(NumericValues::new("mean", [4., 8.])),
            )
            .facet(
                FacetSpec::grid(sites.clone(), CategoryValues::new("arm", cols)?)?
                    .scales(FacetScales::Free),
            )
            .size(940, 700))
        };
        let host = make(["left", "right"])?;
        let plot = host.clone().point_layer(
            BarPointLayer::new(
                CategoryValues::new("category", ["b", "a"])?,
                NumericValues::new("reading", [7., 3.]),
            )
            .split((
                CategoryValues::new("site", ["S", "N"])?,
                CategoryValues::new("arm", ["right", "left"])?,
            )),
        );
        let slot = LayerSlot::Added(0);
        let n = plot.element_ref(
            ElementQuery::root()
                .slot(slot)
                .panel(PanelPath::root().facet(("N", "left"))),
        )?;
        let hidden = plot.edit_elements([n.clone()], [ElementEdit::visible(false)])?;
        let snapshot = hidden.read_element(&n)?;
        // Same individual keys, neither original intersection.
        assert!(make(["right", "left"])?.add(snapshot.clone()).is_err());
        let frame = host.add(snapshot)?.render_for_picking()?;
        let mut marks = frame
            .elements()
            .iter()
            .filter(|m| m.layer_slot() == Some(slot));
        let only = marks.next().unwrap();
        assert_eq!(only.panel(), &PanelPath::root().facet(("S", "right")));
        assert!(marks.next().is_none());
        Ok(())
    }
}
