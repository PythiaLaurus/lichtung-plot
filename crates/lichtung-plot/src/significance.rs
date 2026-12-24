//! Significance bracket planning and rendering for categorical plots.

mod band;
mod binding;
mod layout;
mod report;
mod spec;
pub use binding::{
    significance_attached, significance_pairwise, SignificanceBinding, SignificanceFacetInput,
    SignificanceMarkInput, SignificanceTargetInput,
};
pub use layout::{SignificanceLayout, SignificanceOrder, SignificancePlacement};
pub(crate) use report::visible;
pub use report::SignificanceComparison;

pub use spec::SignificanceAnnotation;
pub use spec::{Attached, Pairwise, Significance, SignificanceMark, SignificanceTarget};

use crate::{data::RawKey, CategoryValues, Error};

use crate::layout::kernel::SpatialRounding;
use crate::layout::{DeferredAnnotationTextPlan, PhysicalTextAlignment, PixelRect};
use crate::orchestrator::registration::PlotRegistration;
use crate::render::backend::{
    Backend, BracketOrientation, BracketStyle, PlannedSignificanceCall, SignificanceBracket,
};
use crate::theme::annotation::EffectiveSignificance;
use crate::theme::spacing::ExactLength;

#[derive(Debug)]
pub(crate) struct SignificancePlan {
    pub(crate) y_range: (f64, f64),
    pub(crate) brackets: Vec<PlannedSignificanceBracket>,
    band: Option<band::Band>,
    pub(crate) hidden: Vec<usize>,
}

#[derive(Debug)]
pub(crate) struct PlannedSignificanceBracket {
    pub(crate) source_index: usize,
    level: usize,
    pub(crate) capture: std::sync::Arc<crate::text::target::TextCapture>,
    pub(crate) geometry: SignificanceBracket,
    pub(crate) label: DeferredAnnotationTextPlan,
    pub(crate) style: BracketStyle,
}

#[derive(Debug)]
struct BracketMetrics {
    tick_height: ExactLength,
    label_gap: ExactLength,
    data_gap: ExactLength,
    level_step: ExactLength,
    panel_padding: ExactLength,
}

#[derive(Debug, Clone, Copy)]
#[expect(
    dead_code,
    reason = "non-default constraints have no runtime constructor"
)]
enum LegendAnnotationConstraint {
    NoObstacle,
    TopCeiling(f64),
    UnsupportedInside,
}

#[derive(Debug)]
struct ResolvedComparison {
    source_index: usize,
    left: usize,
    right: usize,
    level: usize,
    anchors: [f64; 2],
    adjusted_gap: Option<f64>,
    label: DeferredAnnotationTextPlan,
}

#[expect(
    clippy::too_many_arguments,
    reason = "scoped annotation references are independent of the original range and geometry inputs"
)]
pub(crate) fn plan<'a>(
    registered: &PlotRegistration<'_>,
    annotations: impl Iterator<Item = &'a SignificanceAnnotation> + Clone,
    categories: &[String],
    rendered_maxima: &[f64],
    y_range: (f64, f64),
    projection: &crate::layout::Projection,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<SignificancePlan, crate::layout::fit::PlanError> {
    let effective =
        theme.effective_significance(registered.source.significance_mark_style_override())?;
    let targets = category_keys(registered.source, true, categories)?
        .into_iter()
        .map(SignificanceTarget::category)
        .collect::<Vec<_>>();
    plan_comparisons_at_with_label(
        annotations,
        categories,
        rendered_maxima,
        None,
        &targets,
        y_range,
        registered
            .axes
            .categories(0)
            .and(registered.raw_windows()[0])
            .map(|window| window.pair()),
        registered.raw_windows()[1].map(|window| window.pair()),
        projection,
        LegendAnnotationConstraint::NoObstacle,
        false,
        registered
            .source
            .payload
            .significance_layout
            .unwrap_or_default(),
        &effective,
        theme,
        scope,
    )
}

pub(crate) fn category_keys(
    chart: &crate::builder::PlotDescription,
    x_axis: bool,
    levels: &[String],
) -> Result<Vec<RawKey>, Error> {
    let primary = chart.automatic_axis_category_values(chart.kind(), x_axis);
    let host_labels = chart.get_labels();
    if chart.added_layers_spec().is_empty() {
        return level_keys(primary, host_labels, levels);
    }
    crate::data::source::collect_source(levels.iter().map(|level| {
        if let Some(key) = primary.and_then(|values| values.key_for_level(level)) {
            return Ok(key);
        }
        if let Some((key, _)) = host_labels.captured_identity(level) {
            return Ok(key.clone());
        }
        for entry in chart.added_layers_spec() {
            let found = match &entry.content {
                crate::builder::AddedLayerContent::Authored(layer) => {
                    let vals = if x_axis {
                        layer.x.as_ref()
                    } else {
                        layer.y.as_ref()
                    };
                    match vals {
                        Some(crate::data::AxisValues::Category(c)) => c.key_for_level(level),
                        Some(crate::data::AxisValues::Keys(kv)) => kv
                            .iter()
                            .flatten()
                            .find(|k| crate::labels::format_raw_key_display(k) == *level)
                            .cloned(),
                        _ => None,
                    }
                }
                crate::builder::AddedLayerContent::Scientific(sci) => sci
                    .source
                    .automatic_axis_category_values(sci.source.kind(), x_axis)
                    .and_then(|c| c.key_for_level(level))
                    .or_else(|| {
                        sci.source
                            .get_labels()
                            .captured_identity(level)
                            .map(|(k, _)| k.clone())
                    }),
            };
            if let Some(key) = found {
                return Ok(key);
            }
        }
        Err(Error::Render(
            format!(
                "categorical level {} has no original key",
                host_labels.describe_identity(level)
            )
            .into(),
        ))
    }))
}

pub(crate) fn series_keys(
    chart: &crate::builder::PlotDescription,
    levels: &[String],
) -> Result<Vec<RawKey>, Error> {
    let values = chart
        .group_col()
        .and_then(|column| match chart.data_column(column) {
            Some(crate::data::DataColumn::Category(values)) => Some(values),
            _ => None,
        })
        .or_else(|| chart.legend_group_values());
    level_keys(values, chart.get_labels(), levels)
}

fn missing_level(labels: &crate::formatting::Labels, level: &str) -> Error {
    Error::Render(
        format!(
            "categorical level {} has no original key",
            labels.describe_identity(level)
        )
        .into(),
    )
}

fn level_keys(
    values: Option<&CategoryValues>,
    labels: &crate::formatting::Labels,
    levels: &[String],
) -> Result<Vec<RawKey>, Error> {
    if levels.is_empty() {
        crate::operation::check()?;
        return Ok(Vec::new());
    }
    let Some(values) = values else {
        return crate::data::source::collect_source(levels.iter().map(|level| {
            labels
                .captured_identity(level)
                .map(|(key, _)| key.clone())
                .ok_or_else(|| missing_level(labels, level))
        }));
    };
    let keys = values.level_keys()?;
    let mut by_level = std::collections::HashMap::new();
    crate::operation::check()?;
    by_level
        .try_reserve(values.levels().len())
        .map_err(|error| {
            Error::Render(format!("categorical level key index storage: {error}").into())
        })?;
    for (level, key) in values.levels().iter().zip(keys) {
        crate::operation::check()?;
        by_level.insert(level.as_str(), key);
    }
    crate::data::source::collect_source(levels.iter().map(|level| {
        by_level
            .get(level.as_str())
            .cloned()
            .or_else(|| labels.captured_identity(level).map(|(key, _)| key.clone()))
            .ok_or_else(|| missing_level(labels, level))
    }))
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    reason = "the private planner keeps validated anchors, ranges, and panel geometry together"
)]
fn plan_comparisons_at_with_label<'a>(
    annotations: impl Iterator<Item = &'a SignificanceAnnotation> + Clone,
    categories: &[String],
    rendered_maxima: &[f64],
    anchor_positions: Option<&[(usize, f64)]>,
    anchor_targets: &[SignificanceTarget],
    y_range: (f64, f64),
    categorical_x_override: Option<(f64, f64)>,
    y_limits: Option<(f64, f64)>,
    projection: &crate::layout::Projection,
    legend_constraint: LegendAnnotationConstraint,
    horizontal: bool,
    layout: SignificanceLayout,
    effective: &EffectiveSignificance,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<SignificancePlan, crate::layout::fit::PlanError> {
    let physical = projection.panel_box();
    let panel = if horizontal {
        PixelRect::new(physical.y0, physical.y1, physical.x0, physical.x1)
    } else {
        physical
    };
    validate_range(y_range, y_limits.is_some())?;
    if categories.len() != rendered_maxima.len()
        || anchor_positions.is_some_and(|positions| positions.len() != categories.len())
        || anchor_targets.len() != categories.len()
        || categories.is_empty()
    {
        return Err(render_error(format!(
            "significance placement requires one rendered maximum per category ({} categories, {} maxima)",
            categories.len(),
            rendered_maxima.len()
        )).into());
    }
    if !panel.x0.is_finite()
        || !panel.x1.is_finite()
        || !panel.y0.is_finite()
        || !panel.y1.is_finite()
        || panel.width() <= 0.0
        || panel.height() <= 0.0
    {
        return Err(render_error(format!(
            "significance placement requires a finite positive plot panel; got {panel:?}"
        ))
        .into());
    }
    if matches!(legend_constraint, LegendAnnotationConstraint::TopCeiling(ceiling) if !ceiling.is_finite())
    {
        return Err(render_error(
            "significance placement received a non-finite annotation ceiling",
        )
        .into());
    }
    for (index, maximum) in rendered_maxima.iter().enumerate() {
        if !maximum.is_finite() {
            return Err(render_error(format!(
                "significance placement received a non-finite rendered maximum for category {:?} at index {index}",
                categories[index]
            )).into());
        }
    }
    for (index, category) in categories.iter().enumerate() {
        if categories[..index].iter().any(|seen| seen == category) {
            return Err(render_error(format!(
                "significance placement requires unique category labels; {category:?} appears more than once"
            )).into());
        }
    }

    let mut resolved = Vec::new();
    let mut comparison_pairs = Vec::new();
    let mut hidden = Vec::new();
    let eligible = crate::data::source::collect_source(
        annotations
            .clone()
            .enumerate()
            .filter(|(_, annotation)| annotation.endpoints().is_some() && !layout.hides(annotation))
            .map(|(index, _)| Ok(index)),
    )?;
    for (source_index, annotation) in annotations.enumerate() {
        let Some((endpoint_a, endpoint_b)) = annotation.endpoints() else {
            continue;
        };
        if anchor_positions.is_none() {
            validate_bracket(annotation, categories, anchor_targets)?;
        } else if endpoint_a == endpoint_b {
            return Err(Error::Data(
                format!(
                    "significance comparison endpoints must be different; both were {:?}",
                    endpoint_a.get_category()
                )
                .into(),
            )
            .into());
        }
        let index = |endpoint: &SignificanceTarget| {
            anchor_targets
                .iter()
                .position(|target| target == endpoint)
                .ok_or_else(|| {
                    Error::Data(
                        format!("significance target {endpoint:?} has no rendered anchor").into(),
                    )
                })
        };
        let (a, b) = (index(endpoint_a)?, index(endpoint_b)?);
        if anchor_positions.is_some_and(|positions| positions[a] == positions[b]) {
            return Err(Error::Data(format!(
                "significance comparison targets {endpoint_a:?} and {endpoint_b:?} resolve to the same rendered anchor"
            ).into()).into());
        }
        let pair = (a.min(b), a.max(b));
        if comparison_pairs.contains(&pair) {
            return Err(Error::Data(format!(
                "duplicate significance comparison for {:?} and {:?}; each unordered category pair may appear only once",
                categories[pair.0], categories[pair.1]
            ).into()).into());
        }
        comparison_pairs.push(pair);
        let source = annotation.mark().glyph()?;
        if layout.hides(annotation) {
            crate::data::source::reserve_source(&mut hidden, 1)?;
            hidden.push(source_index);
            continue;
        }
        let text_plan =
            crate::layout::fit::measured(crate::layout::text::request::measure_occurrence(
                theme,
                source,
                crate::text::TextAppearance {
                    theme: &effective.label,
                    exact_override: effective.exact_override,
                    layout: theme.text_layouts.significance.as_ref(),
                },
                i64::MAX,
                if horizontal {
                    PhysicalTextAlignment::Start
                } else {
                    PhysicalTextAlignment::Center
                },
                "significance bracket label",
                scope,
                (source_index, &eligible),
            ))?;
        let anchor = |index: usize| {
            let (owner, value) = anchor_positions
                .map_or_else(|| (index, index as f64 + 0.5), |positions| positions[index]);
            projection.for_mark_slot(owner).try_project_axis(
                if horizontal {
                    crate::layout::AxisSide::Left
                } else {
                    crate::layout::AxisSide::Bottom
                },
                value,
            )
        };
        resolved.push(ResolvedComparison {
            source_index,
            left: pair.0,
            right: pair.1,
            level: 0,
            adjusted_gap: None,
            anchors: [anchor(pair.0)?, anchor(pair.1)?],
            label: DeferredAnnotationTextPlan::from_resolved(text_plan),
        });
    }

    if resolved.is_empty() {
        let planned_range = match (legend_constraint, y_limits) {
            (LegendAnnotationConstraint::TopCeiling(ceiling), None) => fit_data_below_ceiling(
                y_range,
                panel,
                rendered_maxima,
                ceiling,
                &bracket_metrics(effective, layout)?,
            )?,
            _ => y_range,
        };
        return Ok(SignificancePlan {
            y_range: planned_range,
            brackets: Vec::new(),
            band: None,
            hidden,
        });
    }

    let metrics = bracket_metrics(effective, layout)?;
    if categorical_x_override.is_some() {
        return Err(render_error(
            "categorical x_limits cannot be used with visible significance comparisons because bracket endpoints would not align; remove x_limits or remove the comparisons",
        ).into());
    }
    let annotation_ceiling = match legend_constraint {
        LegendAnnotationConstraint::NoObstacle => None,
        LegendAnnotationConstraint::TopCeiling(ceiling) => Some(ceiling),
        LegendAnnotationConstraint::UnsupportedInside => {
            return Err(render_error(
                "significance brackets cannot safely avoid a centered or bottom inside legend; use a top-aligned, outside, or hidden legend",
            ).into());
        }
    };
    let global_maximum = rendered_maxima
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);

    let mut labels = crate::data::source::collect_source(
        resolved
            .iter()
            .map(|comparison| Ok(comparison.label.plan.clone())),
    )?;
    crate::layout::text::font_fit::uniform(theme, &mut labels, scope)?;
    for (comparison, label) in resolved.iter_mut().zip(labels) {
        comparison.label = DeferredAnnotationTextPlan::from_resolved(label);
    }
    // Compare projected lengths, not differences of indices in a list that
    // also contains cluster centres and may omit individual series.
    let span = |pair: &ResolvedComparison| match layout.get_order() {
        SignificanceOrder::Anchor => 0.0,
        SignificanceOrder::SpanAscending => {
            let distance = (pair.anchors[1] - pair.anchors[0]).abs();
            (distance * 1024.0).round_ties_even()
        }
    };
    resolved.sort_by(|left, right| {
        span(left)
            .total_cmp(&span(right))
            .then_with(|| left.left.cmp(&right.left))
            .then_with(|| left.right.cmp(&right.right))
            .then_with(|| left.label.plan.source.cmp(&right.label.plan.source))
    });
    // A label can overhang its bracket span. Occupancy therefore follows the
    // complete centered label and bracket ink, not just category indices.
    let mut occupied_levels = Vec::<Vec<(f64, f64)>>::new();

    let reversed = if horizontal {
        projection.x_reversed()
    } else {
        projection.y_reversed()
    };
    let clearance = f64::from(
        theme
            .annotations
            .get_significance()
            .get_bracket_stroke()
            .get_width(),
    ) / 2.0
        + 1. / 1024.;
    for comparison in &mut resolved {
        let start = comparison.anchors[0].min(comparison.anchors[1]);
        let end = comparison.anchors[0].max(comparison.anchors[1]);
        let center = f64::midpoint(start, end);
        let footprint = label_footprint(&comparison.label.plan, horizontal)?;
        let (lower, upper) = if horizontal {
            (footprint.y0, footprint.y1)
        } else {
            (footprint.x0, footprint.x1)
        };
        let interval = (
            start.min(center + lower) - clearance,
            end.max(center + upper) + clearance,
        );
        let mut first_free = None;
        for (level, occupied) in occupied_levels.iter().enumerate() {
            let mut free = true;
            for previous in occupied {
                if interval.0 < previous.1 && previous.0 < interval.1 {
                    free = false;
                    break;
                }
            }
            if free {
                first_free = Some(level);
                break;
            }
        }
        let level = first_free.unwrap_or(occupied_levels.len());
        if level == occupied_levels.len() {
            occupied_levels.push(Vec::new());
        }
        occupied_levels[level].push(interval);
        comparison.level = level;
    }

    let (planned_range, line_positions, band) = if layout.get_placement()
        == SignificancePlacement::Outside
    {
        let (band, positions) = band::Band::measure(
            &mut resolved,
            occupied_levels.len(),
            &metrics,
            horizontal,
            reversed,
            clearance,
        )?;
        (y_range, positions, Some(band))
    } else {
        let mut level_maxima = vec![f64::NEG_INFINITY; occupied_levels.len()];
        let mut level_label_extents = vec![0.0_f64; occupied_levels.len()];
        for comparison in &mut resolved {
            let span_maximum = rendered_maxima[comparison.left..=comparison.right]
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            level_maxima[comparison.level] = level_maxima[comparison.level].max(span_maximum);
            let footprint = label_footprint(&comparison.label.plan, horizontal)?;
            let label_extent = if reversed {
                // Mirror the shelf, not the text. Include the ink on both sides
                // of the baseline and shift the anchor clear of the stroke.
                let (lo, hi) = if horizontal {
                    (footprint.x0, footprint.x1)
                } else {
                    (footprint.y0, footprint.y1)
                };
                let offset = hi.max(0.) + clearance;
                comparison.adjusted_gap = Some(effective.gap_pixels()? + offset);
                offset + (-lo).max(0.) + clearance
            } else if horizontal {
                footprint.x1.max(comparison.label.plan.occupied_size().0)
            } else {
                footprint.y1.max(comparison.label.plan.occupied_size().1)
            };
            level_label_extents[comparison.level] =
                level_label_extents[comparison.level].max(label_extent);
        }

        let available_height = annotation_capacity(panel, annotation_ceiling)?
            .pixels_rounded(SpatialRounding::Floor)?;
        let mut minimum_height = metrics.data_gap.add_length(&metrics.tick_height);
        for extent in level_label_extents
            .iter()
            .take(level_label_extents.len().saturating_sub(1))
        {
            minimum_height =
                minimum_height.add_length(&significance_level_spacing(*extent, &metrics)?);
        }
        let minimum_height = minimum_height
            .add_pixels(level_label_extents.last().copied().unwrap_or_default())?
            .add_length(&metrics.label_gap)
            .add_length(&metrics.panel_padding.times(3))
            .pixels_rounded(SpatialRounding::Ceil)?;
        if available_height <= minimum_height {
            return Err(scope.failure(crate::layout::fit::FitKind::TrackOrResidual, format!(
            "plot panel space below the inside legend is too short for {} significance level(s): {:.1}px available, more than {:.1}px required; increase chart height, move/hide the legend, or reduce comparisons",
            level_maxima.len(),
            available_height,
            minimum_height
        )).into());
        }

        let (planned_range, line_positions) = if let Some(limits) = y_limits {
            let Some(lines) = place_lines(
                limits,
                panel,
                &level_maxima,
                &level_label_extents,
                annotation_ceiling,
                global_maximum,
                &metrics,
            )?
            else {
                let suggested = expand_upper_limit(
                    limits,
                    panel,
                    &level_maxima,
                    &level_label_extents,
                    annotation_ceiling,
                    global_maximum,
                    &metrics,
                )?
                .0;
                let remedy = if annotation_ceiling.is_some() {
                    "increase the upper limit, move/hide the legend, or use automatic y limits"
                } else {
                    "increase the upper limit or use automatic y limits"
                };
                return Err(scope.failure(crate::layout::fit::FitKind::OverlayCollision, format!(
                "explicit y_limits ({}, {}) leave insufficient room for significance brackets; y_max must be at least {}; {remedy}",
                limits.0, limits.1, suggested.1
            )).into());
            };
            (limits, lines)
        } else if let Some(lines) = place_lines(
            y_range,
            panel,
            &level_maxima,
            &level_label_extents,
            annotation_ceiling,
            global_maximum,
            &metrics,
        )? {
            (y_range, lines)
        } else {
            expand_upper_limit(
                y_range,
                panel,
                &level_maxima,
                &level_label_extents,
                annotation_ceiling,
                global_maximum,
                &metrics,
            )?
        };

        let mut lines = line_positions;
        if reversed {
            for line in &mut lines {
                *line = panel.y1 - (*line - panel.y0);
            }
        }
        (planned_range, lines, None)
    };

    resolved.sort_by(|left, right| {
        left.level
            .cmp(&right.level)
            .then_with(|| left.left.cmp(&right.left))
            .then_with(|| left.right.cmp(&right.right))
            .then_with(|| left.label.plan.source.cmp(&right.label.plan.source))
    });
    let mut brackets = crate::layout::fit::collect(
        "significance brackets",
        resolved.into_iter().map(|comparison| {
            let [x_left, x_right] = comparison.anchors;
            let mut style =
                effective.bracket_style(&comparison.label.plan, &metrics.tick_height)?;
            style.reversed = reversed;
            if let Some(gap) = comparison.adjusted_gap {
                style.label_gap = gap;
            }
            Ok(PlannedSignificanceBracket {
                source_index: comparison.source_index,
                level: comparison.level,
                capture: std::sync::Arc::default(),
                geometry: SignificanceBracket {
                    x_left,
                    x_right,
                    y: line_positions[comparison.level],
                    label: comparison.label.plan.source.clone(),
                    orientation: if horizontal {
                        BracketOrientation::Horizontal
                    } else {
                        BracketOrientation::Vertical
                    },
                },
                style,
                label: comparison.label,
            })
        }),
    )?;

    if band.is_none() {
        validate_packing(&mut brackets, physical, horizontal, scope)?;
    }
    Ok(SignificancePlan {
        y_range: planned_range,
        brackets,
        band,
        hidden,
    })
}

fn validate_packing(
    brackets: &mut [PlannedSignificanceBracket],
    containing: PixelRect,
    horizontal: bool,
    scope: &crate::layout::fit::FitScope,
) -> Result<(), crate::layout::fit::PlanError> {
    let mut labels = Vec::new();
    crate::data::source::reserve_source(&mut labels, brackets.len())?;
    for bracket in brackets.iter_mut() {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        let canonical =
            crate::render::backend::validate_bracket(&bracket.geometry, &bracket.style)?;
        let placement =
            crate::render::backend::planned_bracket_placement(canonical, &bracket.label.plan)?;
        let label = crate::layout::text::placement::contain(
            bracket.label.plan.clone(),
            placement,
            containing,
            &scope.child(crate::layout::AddressRole::Annotation, bracket.source_index)?,
        )?;
        labels.push(crate::render::backend::PlacedText {
            plan: label,
            placement,
        });
        let path_only =
            DeferredAnnotationTextPlan::from_resolved(bracket.label.plan.clone().hide()?);
        geometry.bracket(PlannedSignificanceCall {
            capture: None,
            bracket: &bracket.geometry,
            style: &bracket.style,
            label: &path_only,
        })?;
        if geometry.bounds().iter().any(|ink| {
            ink.left < containing.x0
                || ink.right > containing.x1
                || ink.bottom < containing.y0
                || ink.top > containing.y1
        }) {
            return Err(scope
                .child(crate::layout::AddressRole::Annotation, bracket.source_index)?
                .failure(
                    crate::layout::fit::FitKind::OverlayCollision,
                    "significance bracket path exceeds its assigned panel",
                )
                .into());
        }
    }
    let indices = crate::data::source::collect_source(
        brackets.iter().map(|bracket| Ok(bracket.source_index)),
    )?;
    crate::layout::text::visibility::apply(&mut labels, &indices, containing, horizontal, scope)?;
    crate::layout::text::visibility::require_nonoverlap(&mut labels, scope)?;
    for (bracket, label) in brackets.iter_mut().zip(labels) {
        bracket.label = DeferredAnnotationTextPlan::from_resolved(label.plan);
    }

    Ok(())
}

fn label_footprint(
    plan: &crate::layout::ResolvedTextPlan,
    horizontal: bool,
) -> Result<PixelRect, Error> {
    use crate::render::backend::{PlannedTextPlacement, Point2D, TextAnchor};
    let default = if horizontal {
        PlannedTextPlacement::middle(Point2D::new(0.0, 0.0), TextAnchor::Start, 0.0)
    } else {
        PlannedTextPlacement::baseline(Point2D::new(0.0, 0.0), TextAnchor::Middle, 0.0)
    };
    let placement = crate::layout::text::placement::resolve(default, plan, None)?;
    crate::layout::text::placement::footprint(placement, plan)
}

/// Series anchors for a categorical family. Bars use their measured centers,
/// including the per-category pitch and gaps chosen for this panel.
#[derive(Clone, Copy)]
pub(crate) enum GroupAnchors<'a> {
    Uniform(f64),
    Explicit(&'a [Vec<f64>]),
    Bars(&'a crate::plots::bar_data::geometry::BarCenters),
}

/// Plan exact grouped dodge anchors for a vertical categorical plot.
#[expect(
    clippy::too_many_arguments,
    reason = "grouped anchors require explicit data, geometry, and legend constraints"
)]
pub(crate) fn plan_grouped<'a>(
    registered: &PlotRegistration<'_>,
    annotations: impl Iterator<Item = &'a SignificanceAnnotation> + Clone,
    categories: &[String],
    groups: &[String],
    rendered_maxima: &[Vec<f64>],
    group_width: GroupAnchors<'_>,
    y_range: (f64, f64),
    projection: &crate::layout::Projection,
    stacked: bool,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<SignificancePlan, crate::layout::fit::PlanError> {
    plan_grouped_oriented(
        registered,
        annotations,
        categories,
        groups,
        rendered_maxima,
        group_width,
        y_range,
        projection,
        LegendAnnotationConstraint::NoObstacle,
        stacked.then_some("series-qualified significance targets are ambiguous for stacked bars"),
        false,
        theme,
        scope,
    )
}

/// Plan exact grouped or ungrouped anchors at explicit prepared positions for either orientation.
#[expect(
    clippy::too_many_arguments,
    reason = "explicit-anchor significance planning requires data, positions, orientation, and ambiguity policy"
)]
pub(crate) fn plan_grouped_at<'a>(
    registered: &PlotRegistration<'_>,
    annotations: impl Iterator<Item = &'a SignificanceAnnotation> + Clone,
    categories: &[String],
    groups: &[String],
    rendered_maxima: &[Vec<f64>],
    explicit_positions: &[Vec<f64>],
    numeric_range: (f64, f64),
    projection: &crate::layout::Projection,
    horizontal: bool,
    series_ambiguous_reason: Option<&str>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<SignificancePlan, crate::layout::fit::PlanError> {
    let result = plan_grouped_oriented(
        registered,
        annotations,
        categories,
        groups,
        rendered_maxima,
        GroupAnchors::Explicit(explicit_positions),
        numeric_range,
        projection,
        LegendAnnotationConstraint::NoObstacle,
        series_ambiguous_reason,
        horizontal,
        theme,
        scope,
    );
    if horizontal {
        result.map_err(orient_horizontal_error)
    } else {
        result
    }
}

fn orient_horizontal_error(error: crate::layout::fit::PlanError) -> crate::layout::fit::PlanError {
    let orient = |message: &str| {
        message
            .replace("y_limits", "x_limits")
            .replace("y_max", "x_max")
            .replace("automatic y", "automatic x")
            .replace(" y range", " x range")
            .replace("categorical x_limits", "categorical y_limits")
            .replace("top-aligned", "right-aligned")
    };
    match error {
        crate::layout::fit::PlanError::Fatal(Error::Render(message)) => {
            Error::Render(message.map_message(orient)).into()
        }
        crate::layout::fit::PlanError::Fit(mut failure) => {
            failure.message = orient(&failure.message);
            failure.into()
        }
        other @ crate::layout::fit::PlanError::Fatal(_) => other,
    }
}

/// Plan transposed brackets to the right of horizontal categorical marks.
#[expect(
    clippy::too_many_arguments,
    reason = "horizontal anchors require explicit data, geometry, and stacking policy"
)]
pub(crate) fn plan_horizontal<'a>(
    registered: &PlotRegistration<'_>,
    annotations: impl Iterator<Item = &'a SignificanceAnnotation> + Clone,
    categories: &[String],
    groups: &[String],
    rendered_maxima: &[Vec<f64>],
    group_width: GroupAnchors<'_>,
    x_range: (f64, f64),
    projection: &crate::layout::Projection,
    stacked: bool,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<SignificancePlan, crate::layout::fit::PlanError> {
    plan_grouped_oriented(
        registered,
        annotations,
        categories,
        groups,
        rendered_maxima,
        group_width,
        x_range,
        projection,
        LegendAnnotationConstraint::NoObstacle,
        stacked.then_some("series-qualified significance targets are ambiguous for stacked bars"),
        true,
        theme,
        scope,
    )
    .map_err(orient_horizontal_error)
}

#[expect(
    clippy::too_many_arguments,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "grouped vertical and horizontal planners share one exact-anchor implementation"
)]
fn plan_grouped_oriented<'a>(
    registered: &PlotRegistration<'_>,
    annotations: impl Iterator<Item = &'a SignificanceAnnotation> + Clone,
    categories: &[String],
    groups: &[String],
    rendered_maxima: &[Vec<f64>],
    group_width: GroupAnchors<'_>,
    numeric_range: (f64, f64),
    projection: &crate::layout::Projection,
    legend_constraint: LegendAnnotationConstraint,
    series_ambiguous_reason: Option<&str>,
    horizontal: bool,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<SignificancePlan, crate::layout::fit::PlanError> {
    if categories.is_empty()
        || rendered_maxima.len() != categories.len()
        || rendered_maxima
            .iter()
            .any(|maxima| maxima.len() != groups.len().max(1))
        || matches!(group_width, GroupAnchors::Explicit(positions) if {
            positions.len() != categories.len()
                || positions.iter().any(|row| row.len() != groups.len().max(1))
        })
    {
        return Err(render_error(
            "grouped significance placement requires one maximum per category and series anchor",
        )
        .into());
    }
    let category_keys = registered
        .axes
        .groups(usize::from(horizontal))
        .filter(|g| g.keys.len() == categories.len())
        .map_or_else(
            || category_keys(registered.source, !horizontal, categories),
            |g| Ok(g.keys.clone()),
        )?;
    let group_keys = match registered.family.as_ref() {
        crate::orchestrator::registration::FamilyRef::Distribution {
            marks: crate::plots::categorical_distribution::PreparedDistribution::Violin(v),
            ..
        } if !v.series_keys.is_empty() && v.series_keys.len() == groups.len() => {
            v.series_keys.clone()
        }
        _ => series_keys(registered.source, groups)?,
    };
    let group_count = groups.len().max(1);
    let mut labels = Vec::new();
    let mut targets = Vec::new();
    let mut maxima = Vec::new();
    let mut positions = Vec::new();
    for (category_index, category) in category_keys.iter().enumerate() {
        labels.push(format!("{category_index}-cluster"));
        targets.push(SignificanceTarget::category(category.clone()));
        maxima.push(
            rendered_maxima[category_index]
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max),
        );
        let cluster = category_index as f64 + 0.5;
        let position = match group_width {
            GroupAnchors::Bars(centers) if groups.is_empty() => {
                centers.get(category_index, None).unwrap_or(cluster)
            }
            _ => cluster,
        };
        positions.push((category_index, position));
        if series_ambiguous_reason.is_some() {
            continue;
        }
        for (group_index, group) in group_keys.iter().enumerate() {
            if !rendered_maxima[category_index][group_index].is_finite() {
                continue;
            }
            let center = match group_width {
                GroupAnchors::Explicit(positions) => positions[category_index][group_index],
                GroupAnchors::Uniform(span) => {
                    cluster + ((group_index as f64 + 0.5) / group_count as f64 - 0.5) * span
                }
                GroupAnchors::Bars(centers) => {
                    let Some(center) = centers.get(category_index, Some(group_index)) else {
                        continue;
                    };
                    center
                }
            };
            labels.push(format!("{category_index}-series-{group_index}"));
            targets.push(SignificanceTarget::category_series(
                category.clone(),
                group.clone(),
            ));
            maxima.push(rendered_maxima[category_index][group_index]);
            positions.push((category_index, center));
        }
    }
    let mut order = (0..labels.len()).collect::<Vec<_>>();
    order.sort_by(|left, right| {
        positions[*left]
            .0
            .cmp(&positions[*right].0)
            .then_with(|| positions[*left].1.total_cmp(&positions[*right].1))
    });
    let labels = order
        .iter()
        .map(|index| labels[*index].clone())
        .collect::<Vec<_>>();
    let targets = order
        .iter()
        .map(|index| targets[*index].clone())
        .collect::<Vec<_>>();
    let maxima = order.iter().map(|index| maxima[*index]).collect::<Vec<_>>();
    let positions = order
        .iter()
        .map(|index| positions[*index])
        .collect::<Vec<_>>();
    for annotation in annotations.clone() {
        if let Some((endpoint_a, endpoint_b)) = annotation.endpoints() {
            if let Some(reason) = series_ambiguous_reason {
                if endpoint_a.get_series().is_some() || endpoint_b.get_series().is_some() {
                    return Err(Error::Data(reason.into()).into());
                }
            }
            resolve_grouped_endpoint(
                endpoint_a,
                &category_keys,
                &group_keys,
                rendered_maxima,
                group_width,
            )?;
            resolve_grouped_endpoint(
                endpoint_b,
                &category_keys,
                &group_keys,
                rendered_maxima,
                group_width,
            )?;
        }
    }
    let effective =
        theme.effective_significance(registered.source.significance_mark_style_override())?;
    plan_comparisons_at_with_label(
        annotations,
        &labels,
        &maxima,
        Some(&positions),
        &targets,
        numeric_range,
        registered
            .axes
            .categories(usize::from(horizontal))
            .and(registered.raw_windows()[usize::from(horizontal)])
            .map(|window| window.pair()),
        if horizontal {
            registered.raw_windows()[0].map(|window| window.pair())
        } else {
            registered.raw_windows()[1].map(|window| window.pair())
        },
        projection,
        legend_constraint,
        horizontal,
        registered
            .source
            .payload
            .significance_layout
            .unwrap_or_default(),
        &effective,
        theme,
        scope,
    )
}

fn resolve_grouped_endpoint(
    endpoint: &SignificanceTarget,
    categories: &[RawKey],
    groups: &[RawKey],
    rendered_maxima: &[Vec<f64>],
    anchors: GroupAnchors<'_>,
) -> Result<(), Error> {
    let category_index = categories
        .iter()
        .position(|category| category == endpoint.get_category())
        .ok_or_else(|| {
            Error::Data(format!(
                "significance comparison references unknown category {:?}; available categories: {:?}",
                endpoint.get_category(),
                categories
            ).into())
        })?;
    let group_index = if let Some(group) = endpoint.get_series() {
        let index = groups
            .iter()
            .position(|candidate| candidate == group)
            .ok_or_else(|| {
                Error::Data(format!(
                "significance comparison references unknown series {group:?}; available series: {groups:?}"
            ).into())
            })?;
        Some(index)
    } else {
        None
    };
    if let GroupAnchors::Bars(centers) = anchors {
        if groups.is_empty() || group_index.is_some() {
            centers.require(category_index, group_index)?;
        }
    }
    if let Some(index) = group_index {
        if !rendered_maxima[category_index][index].is_finite() {
            return Err(Error::Data(
                format!(
                    "significance target category {:?}, series {:?} has no rendered mark",
                    endpoint.get_category(),
                    groups[index]
                )
                .into(),
            ));
        }
        Ok(())
    } else {
        Ok(())
    }
}

fn validate_range(range: (f64, f64), explicit: bool) -> Result<(), Error> {
    if range.0.is_finite() && range.1.is_finite() && range.0 < range.1 {
        return Ok(());
    }
    let source = if explicit {
        "explicit y_limits"
    } else {
        "y range"
    };
    Err(render_error(format!(
        "significance placement requires finite ascending {source}; got ({}, {})",
        range.0, range.1
    )))
}

fn validate_bracket(
    annotation: &SignificanceAnnotation,
    categories: &[String],
    targets: &[SignificanceTarget],
) -> Result<(), Error> {
    let Some((endpoint_a, endpoint_b)) = annotation.endpoints() else {
        return Ok(());
    };
    if endpoint_a == endpoint_b {
        return Err(Error::Data(
            format!(
                "significance comparison endpoints must be different; both were {:?}",
                endpoint_a.get_category()
            )
            .into(),
        ));
    }
    if endpoint_a.get_series().is_some() || endpoint_b.get_series().is_some() {
        return Err(Error::Data(
            "series-qualified significance targets require rendered series anchors".into(),
        ));
    }
    for target in [endpoint_a, endpoint_b] {
        if !targets.contains(target) {
            return Err(Error::Data(format!(
                "significance comparison references unknown category {:?}; available categories: {}",
                target.get_category(),
                categories.join(", ")
            ).into()));
        }
    }
    annotation.mark().glyph()?;
    Ok(())
}

fn place_lines(
    range: (f64, f64),
    panel: PixelRect,
    level_maxima: &[f64],
    level_label_extents: &[f64],
    annotation_ceiling: Option<f64>,
    global_maximum: f64,
    metrics: &BracketMetrics,
) -> Result<Option<Vec<f64>>, Error> {
    if let Some(ceiling) = annotation_ceiling {
        if !data_fits_below_ceiling(range, panel, global_maximum, ceiling, metrics)? {
            return Ok(None);
        }
    }
    if level_maxima.len() != level_label_extents.len() {
        return Err(render_error("significance level/label counts differ"));
    }
    let capacity =
        annotation_capacity(panel, annotation_ceiling)?.pixels_rounded(SpatialRounding::Floor)?;
    let mut lines = Vec::<ExactLength>::with_capacity(level_maxima.len());
    for (level, maximum) in level_maxima.iter().enumerate() {
        let offset = *maximum - range.0;
        let span = range.1 - range.0;
        if !offset.is_finite() || !span.is_finite() || span <= 0.0 {
            return Err(render_error(
                "significance projection arithmetic is not finite",
            ));
        }
        let fraction = offset / span;
        if !fraction.is_finite() {
            return Err(render_error("significance projection ratio is not finite"));
        }
        let fraction = fraction.clamp(0.0, 1.0);
        let mut line = metrics
            .tick_height
            .add_length(&metrics.data_gap)
            .add_pixels(fraction * panel.height())?;
        if let Some(previous) = lines.last() {
            let next = previous.add_length(&significance_level_spacing(
                level_label_extents[level - 1],
                metrics,
            )?);
            if line.compare(&next).is_lt() {
                line = next;
            }
        }
        let required = line
            .add_length(&metrics.label_gap)
            .add_pixels(level_label_extents[level])?
            .add_length(&metrics.panel_padding)
            .pixels_rounded(SpatialRounding::Ceil)?;
        if required > capacity {
            return Ok(None);
        }
        lines.push(line);
    }
    // Freeze whole positions only after exact level packing and hard fit. The
    // backend still receives its independently selected canonical tick/gap.
    lines
        .iter()
        .map(|line| line.after_pixels(panel.y0))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn significance_level_spacing(
    label_extent: f64,
    metrics: &BracketMetrics,
) -> Result<ExactLength, Error> {
    let occupancy = metrics
        .label_gap
        .add_pixels(label_extent)?
        .add_length(&metrics.tick_height);
    Ok(if metrics.level_step.compare(&occupancy).is_lt() {
        occupancy
    } else {
        metrics.level_step.clone()
    })
}

fn annotation_capacity(panel: PixelRect, ceiling: Option<f64>) -> Result<ExactLength, Error> {
    ExactLength::pixels((ceiling.unwrap_or(panel.y1).min(panel.y1) - panel.y0).max(0.0))
}

fn expand_upper_limit(
    range: (f64, f64),
    panel: PixelRect,
    level_maxima: &[f64],
    level_label_extents: &[f64],
    annotation_ceiling: Option<f64>,
    global_maximum: f64,
    metrics: &BracketMetrics,
) -> Result<((f64, f64), Vec<f64>), Error> {
    let lower = range.0;
    let mut failing_upper = range.1;
    let mut passing_upper = range.1;
    let mut span = (range.1 - lower).max(f64::EPSILON);
    let passing_lines = loop {
        passing_upper = passing_upper
            .max(
                level_maxima
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max),
            )
            .max(global_maximum)
            + span;
        if !passing_upper.is_finite() {
            return Err(render_error(
                "could not find a finite automatic y range for significance brackets; check data magnitudes and chart height",
            ));
        }
        if let Some(lines) = place_lines(
            (lower, passing_upper),
            panel,
            level_maxima,
            level_label_extents,
            annotation_ceiling,
            global_maximum,
            metrics,
        )? {
            break lines;
        }
        failing_upper = passing_upper;
        span *= 2.0;
    };

    let mut lines = passing_lines;
    for _ in 0..64 {
        let midpoint = f64::midpoint(failing_upper, passing_upper);
        if let Some(candidate) = place_lines(
            (lower, midpoint),
            panel,
            level_maxima,
            level_label_extents,
            annotation_ceiling,
            global_maximum,
            metrics,
        )? {
            passing_upper = midpoint;
            lines = candidate;
        } else {
            failing_upper = midpoint;
        }
    }
    Ok(((lower, passing_upper), lines))
}

fn fit_data_below_ceiling(
    range: (f64, f64),
    panel: PixelRect,
    rendered_maxima: &[f64],
    ceiling: f64,
    metrics: &BracketMetrics,
) -> Result<(f64, f64), Error> {
    let maximum = rendered_maxima
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let fits =
        |upper: f64| data_fits_below_ceiling((range.0, upper), panel, maximum, ceiling, metrics);
    if fits(range.1)? {
        return Ok(range);
    }
    let available =
        annotation_capacity(panel, Some(ceiling))?.pixels_rounded(SpatialRounding::Floor)?;
    let required = metrics
        .data_gap
        .add_length(&metrics.panel_padding)
        .pixels_rounded(SpatialRounding::Ceil)?;
    if available <= required {
        return Err(render_error(
            "inside legend leaves no vertical room for categorical data; increase chart height or move/hide the legend",
        ));
    }

    let mut failing_upper = range.1;
    let mut passing_upper = range.1;
    let mut span = range.1 - range.0;
    loop {
        passing_upper = passing_upper.max(maximum) + span;
        if !passing_upper.is_finite() {
            return Err(render_error(
                "could not find a finite automatic y range below the inside legend; check data magnitudes and chart height",
            ));
        }
        if fits(passing_upper)? {
            break;
        }
        failing_upper = passing_upper;
        span *= 2.0;
    }
    for _ in 0..64 {
        let midpoint = f64::midpoint(failing_upper, passing_upper);
        if fits(midpoint)? {
            passing_upper = midpoint;
        } else {
            failing_upper = midpoint;
        }
    }
    Ok((range.0, passing_upper))
}

fn data_fits_below_ceiling(
    range: (f64, f64),
    panel: PixelRect,
    maximum: f64,
    ceiling: f64,
    metrics: &BracketMetrics,
) -> Result<bool, Error> {
    let fraction = ((maximum - range.0) / (range.1 - range.0)).clamp(0.0, 1.0);
    let required = metrics
        .data_gap
        .add_length(&metrics.panel_padding)
        .add_pixels(fraction * panel.height())?
        .pixels_rounded(SpatialRounding::Ceil)?;
    let available =
        annotation_capacity(panel, Some(ceiling))?.pixels_rounded(SpatialRounding::Floor)?;
    Ok(required <= available)
}

fn bracket_metrics(
    effective: &EffectiveSignificance,
    layout: SignificanceLayout,
) -> Result<BracketMetrics, Error> {
    Ok(BracketMetrics {
        tick_height: layout
            .get_tick_height_px()
            .map_or_else(|| effective.tick_height(), ExactLength::pixels)?,
        label_gap: effective.gap.clone(),
        data_gap: effective.data_gap()?,
        level_step: layout
            .get_step_px()
            .map_or_else(|| effective.level_step(), ExactLength::pixels)?,
        panel_padding: effective.panel_padding()?,
    })
}

pub(crate) fn render_selected(
    result: &crate::spec::PlotRenderResult,
    backend: &mut dyn Backend,
) -> Result<(), Error> {
    let Some(plan) = &result.significance else {
        return Ok(());
    };
    for bracket in &plan.brackets {
        backend.draw_planned_bracket(PlannedSignificanceCall {
            capture: (!bracket.label.plan.lines.is_empty()).then_some(&bracket.capture),
            bracket: &bracket.geometry,
            style: &bracket.style,
            label: &bracket.label,
        })?;
    }
    Ok(())
}

fn render_error(message: impl Into<String>) -> Error {
    Error::Render(message.into().into())
}
