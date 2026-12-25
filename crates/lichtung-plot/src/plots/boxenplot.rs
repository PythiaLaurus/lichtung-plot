//! `lichtung-plot::plots::boxenplot` — deep-quantile letter-value plot (boxenplot).
//!
//! Supports both sampled observations (configurable `KDepth` stopping rules,
//! `BoxenWidthMethod` layer width scaling, and strict outer-bound outliers)
//! and caller-supplied [`LetterValues`] without sample re-estimation.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]

use crate::builder::PlotDescription;
use crate::data::{GroupedObservations, PlotData, RawKey};
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::plots::categorical_distribution::{self, DistributionPayload, PreparedDistribution};
use crate::plots::distribution_sample::DistributionObservation;
use crate::render::backend::Point2D;
use crate::spec::{BoxenplotSpec, PlotMeasureContext};
use crate::Error;

pub(crate) mod letter_values;
mod result;
pub(crate) mod stats;
mod summary;

pub use letter_values::{LetterLevel, LetterValueCenters, LetterValueLayers, LetterValues};

#[derive(Debug)]
pub(crate) struct BoxenGroupStats {
    pub(crate) x_index: usize,
    pub(crate) group_index: usize,
    pub(crate) actual_group_key: crate::data::GroupKey,
    pub(crate) median: f64,
    pub(crate) layers: Vec<stats::BoxenLayer>,
    pub(crate) layer_source_rows: Vec<usize>,
    pub(crate) fliers: Vec<DistributionObservation>,
}

#[derive(Debug)]
pub(crate) struct PreparedBoxenplot {
    pub(crate) sample: crate::plots::distribution_sample::DistributionSample,
    pub(crate) stats: Vec<BoxenGroupStats>,
    pub(crate) unit: Option<crate::units::Unit>,
    pub(crate) range: (f64, f64),
    pub(crate) supplied: Option<LetterValues>,
    pub(crate) selected_center_rows: Vec<usize>,
    pub(crate) category_keys: Vec<RawKey>,
    pub(crate) series_keys: Vec<RawKey>,
}

pub(crate) fn compute_display_range(stats: &[BoxenGroupStats], spec: &BoxenplotSpec) -> (f64, f64) {
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    for stat in stats {
        y_min = y_min.min(stat.median);
        y_max = y_max.max(stat.median);
        for layer in &stat.layers {
            y_min = y_min.min(layer.lower);
            y_max = y_max.max(layer.upper);
        }
        if spec.show_fliers {
            for flier in &stat.fliers {
                y_min = y_min.min(flier.value);
                y_max = y_max.max(flier.value);
            }
        }
    }
    (y_min, y_max)
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let PreparedDistribution::Boxenplot(prepared) = categorical_distribution::retained(
        registered.map(|registered| registered.family.as_ref()),
    )?
    else {
        return Err(Error::Render(
            "Boxenplot intrinsic requires prepared letter values".into(),
        ));
    };
    let sample = &prepared.sample;
    let spec = chart.boxenplot_spec();
    let x_levels = &registered
        .expect("prepared Boxenplot occurrence")
        .axes
        .groups(0)
        .expect("prepared distribution categories")
        .raw;
    if x_levels.is_empty() || prepared.stats.len() != sample.groups.len() {
        return Err(Error::Render(
            "Boxenplot summary and populated groups differ".into(),
        ));
    }
    let group_count = sample.group_levels.len();
    let thickness = if group_count > 0 {
        (0.72 / group_count as f64).min(0.32)
    } else {
        0.5
    };
    let fill = theme
        .marks
        .get_fills()
        .get_bodies()
        .get_box_body()
        .backend_style((0, 0, 0));
    let point_style = chart.point_style(
        theme,
        theme.marks.get_neutral_paints().get_box_flier().as_rgb(),
        theme.marks.get_points().get_radii().get_box_flier(),
    );
    let mut pitch = 1.0_f64 / 1024.0;
    let mut numeric = 0.0_f64;
    for (stat, group) in prepared.stats.iter().zip(&sample.groups) {
        let fill = crate::alpha::marks::fill_style(group.fill_alpha, fill.clone());
        let body = crate::render::geometry::rectangular_fill_ink_bounds(&fill)?;
        let (_, out_y) = crate::render::geometry::rectangular_fill_ink_outset(&fill)?;
        let summary = crate::render::geometry::line_ink_width(&crate::alpha::marks::line_style(
            group.line_alpha,
            theme
                .marks
                .get_strokes()
                .get_summaries()
                .get_summary()
                .backend_style(),
        ))?;
        numeric = numeric.max(summary).max(out_y);
        if stat.x_index != group.x_index
            || stat.group_index != group.group_index
            || group.x_index >= x_levels.len()
        {
            return Err(Error::Render(
                "Boxenplot summary is outside its prepared category slot".into(),
            ));
        }
        let center = crate::plots::distribution_sample::center(group, group_count);
        let offset = center - (group.x_index as f64 + 0.5);
        let half = thickness / 2.0;
        let left_room = 0.5 + offset - half;
        let right_room = 0.5 - offset - half;
        if left_room <= 0.0 || right_room <= 0.0 {
            return Err(Error::Render(
                "Boxenplot body exceeds prepared category slot".into(),
            ));
        }
        pitch = pitch.max((1.0 / 1024.0) / thickness);
        if let Some(ink) = body {
            pitch = pitch.max((-ink.left).max(0.0) / left_room);
            pitch = pitch.max(ink.right.max(0.0) / right_room);
        }
        if summary > 0.0 {
            pitch = pitch.max((summary / 2.0) / left_room);
            pitch = pitch.max((summary / 2.0) / right_room);
        }
        if spec.show_fliers && !stat.fliers.is_empty() {
            if let Some(ink) = crate::alpha::marks::point_ink(
                &point_style,
                stat.fliers
                    .iter()
                    .map(|observation| (center, observation.value, observation.alpha)),
            )? {
                let left = ink.ranges[0].0 - (group.x_index as f64 + 0.5);
                let right = ink.ranges[0].1 - (group.x_index as f64 + 0.5);
                pitch = pitch.max((-ink.bounds.left).max(0.0) / (0.5 + left));
                pitch = pitch.max(ink.bounds.right.max(0.0) / (0.5 - right));
                numeric = numeric.max(ink.dimensions().1);
            }
        }
    }
    let count = u32::try_from(x_levels.len())
        .map_err(|_| Error::Render("Boxenplot category count exceeds coordinate range".into()))?;
    let category_span = pitch * f64::from(count);
    if !category_span.is_finite() {
        return Err(Error::Render(
            "Boxenplot category hard span overflowed".into(),
        ));
    }
    Ok((
        category_span,
        if registered.expect("prepared occurrence").raw_windows()[1].is_none() {
            numeric
        } else {
            0.0
        },
    ))
}

pub(crate) fn prepare(
    chart: &PlotDescription,
    data: PlotData<'_, '_>,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedBoxenplot, Vec<String>, Vec<String>), Error> {
    if let Some(supplied) = chart.boxenplot_summary_input() {
        if supplied.flat_median().is_some() && chart.source_row_map().is_some() {
            return Err(Error::Data("boxenplot: flat letter values have no separate center rows; use LetterValues::from_layers for center IDs".into()));
        }
        return summary::prepare_summary(chart, supplied, data);
    }

    let spec = chart.boxenplot_spec();
    let k_depth = spec.effective_k_depth();
    let position = chart.distribution_position(1)?;
    let (mut sample, categories, hue_levels) =
        crate::plots::distribution_sample::prepare_scoped(chart, data, "boxenplot", facet)?;

    let mut stats = crate::data::source::collect_source(sample.groups.iter().map(
        |group| -> Result<BoxenGroupStats, Error> {
            crate::operation::checkpoint()?;
            let mut ys = crate::data::source::collect_source(
                group.observations.iter().map(|o| Ok(o.value)),
            )?;
            let computed = stats::compute_group_letter_stats(&mut ys, k_depth)?;
            let mut fliers = Vec::new();
            for &obs in &group.observations {
                crate::operation::check()?;
                if stats::is_outlier(obs.value, computed.outer_lower, computed.outer_upper) {
                    crate::data::source::push_source(&mut fliers, obs)?;
                }
            }
            crate::data::source::sort_source_by(&mut fliers, |a, b| {
                a.value
                    .total_cmp(&b.value)
                    .then_with(|| a.alpha.slot.cmp(&b.alpha.slot))
            })?;
            let slot = group
                .observations
                .first()
                .expect("nonempty boxenplot sample group")
                .alpha
                .slot;
            let actual_group_key = chart
                .distribution_aggregate_key(slot)
                .ok_or_else(|| Error::Data("boxenplot: missing category or series key".into()))?;
            Ok(BoxenGroupStats {
                x_index: group.x_index,
                group_index: group.group_index,
                actual_group_key,
                median: computed.median,
                layers: computed.layers,
                layer_source_rows: Vec::new(),
                fliers,
            })
        },
    ))?;

    if let Some(convert) = &position {
        for stat in &mut stats {
            stat.median = convert.convert(stat.median)?;
            for layer in &mut stat.layers {
                let (lo, hi) = convert.convert_interval((layer.lower, layer.upper))?;
                layer.lower = lo;
                layer.upper = hi;
            }
            for flier in &mut stat.fliers {
                flier.value = convert.convert(flier.value)?;
            }
            crate::data::source::sort_source_by(&mut stat.fliers, |a, b| {
                a.value
                    .total_cmp(&b.value)
                    .then_with(|| a.alpha.slot.cmp(&b.alpha.slot))
            })?;
        }
        sample.convert_observations(convert)?;
    }

    for stat in &mut stats {
        stats::assign_layer_widths(
            &mut stat.layers,
            spec.width_method,
            position
                .as_ref()
                .is_some_and(crate::units::Converter::is_decreasing),
        )?;
    }

    let range = compute_display_range(&stats, spec);

    Ok((
        PreparedBoxenplot {
            sample,
            stats,
            unit: position.map(|convert| convert.target().clone()),
            range,
            supplied: None,
            selected_center_rows: Vec::new(),
            category_keys: Vec::new(),
            series_keys: Vec::new(),
        },
        categories,
        hue_levels,
    ))
}

impl PreparedBoxenplot {
    pub(crate) fn alpha_guide(
        &self,
        chart: &PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::alpha::AlphaUnitKind;
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let fill = theme.marks.get_fills().get_bodies().get_box_body();
        let spec = chart.boxenplot_spec();
        for (group, stat) in self.sample.groups.iter().zip(&self.stats) {
            let unit = AlphaUnit::aggregate(chart, &group.label, group.group_label.as_deref())?;
            guide.fill(
                AlphaGlyphRole::Fill,
                AlphaUnitKind::Aggregate,
                unit.clone(),
                group.fill_alpha,
                fill.backend_style((0, 0, 0)),
                fill.get_outline()
                    .is_some_and(|outline| outline.mapped_width().is_some()),
            )?;
            guide.line(
                AlphaGlyphRole::Summary,
                AlphaUnitKind::Aggregate,
                unit,
                group.line_alpha,
                theme
                    .marks
                    .get_strokes()
                    .get_summaries()
                    .get_summary()
                    .backend_style(),
                false,
            )?;
            if spec.show_fliers {
                let point = chart.legend_point_style(
                    theme,
                    (0, 0, 0),
                    theme.marks.get_points().get_radii().get_box_flier(),
                );
                for flier in &stat.fliers {
                    guide.point(AlphaGlyphRole::Outlier, flier.alpha, point.clone(), false)?;
                }
            }
        }
        Ok(())
    }
}

/// Progressively tint a base RGB color toward white for outer letter-value layers.
fn layer_tint(base: (u8, u8, u8), depth_idx: usize, total_layers: usize) -> (u8, u8, u8) {
    if total_layers <= 1 || depth_idx == 0 {
        return base;
    }
    let frac = (depth_idx as f64 / total_layers as f64) * 0.65;
    let blend = |c: u8| -> u8 {
        let cf = f64::from(c);
        (cf + (255.0 - cf) * frac).round().clamp(0.0, 255.0) as u8
    };
    (blend(base.0), blend(base.1), blend(base.2))
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let PreparedDistribution::Boxenplot(prepared) =
        categorical_distribution::retained(Some(context.family()?))?
    else {
        return Err(Error::Render("boxenplot requires retained letter values".into()).into());
    };
    let theme = request;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let sample = &prepared.sample;
    let stats = &prepared.stats;
    let spec = chart.boxenplot_spec();
    let x_levels = &context
        .registered
        .axes
        .groups(0)
        .expect("prepared distribution categories")
        .raw;
    let group_levels = &sample.group_levels;
    let group_active = !group_levels.is_empty();
    let base_y_range = layout.projection.y_range();

    let mut rendered_maxima =
        crate::data::source::collect_source((0..x_levels.len()).map(|_| Ok(f64::NEG_INFINITY)))?;
    let mut grouped_maxima = crate::data::source::collect_source((0..x_levels.len()).map(|_| {
        crate::data::source::collect_source(
            (0..group_levels.len().max(1)).map(|_| Ok(f64::NEG_INFINITY)),
        )
    }))?;
    for stat in stats {
        let mut maximum = stat.median;
        for layer in &stat.layers {
            maximum = maximum.max(layer.upper);
        }
        if spec.show_fliers {
            for flier in &stat.fliers {
                maximum = maximum.max(flier.value);
            }
        }
        rendered_maxima[stat.x_index] = rendered_maxima[stat.x_index].max(maximum);
        grouped_maxima[stat.x_index][stat.group_index] = maximum;
    }

    let colors = {
        let retained = categorical_distribution::retained(Some(context.family()?))?;
        retained.resolved_colors(
            chart,
            &context.registered.axes,
            context
                .registered
                .categorical
                .as_ref()
                .expect("prepared color binding"),
            theme,
            data.source_resources(),
            false,
        )?
    };
    let significance = if group_levels.is_empty() {
        crate::significance::plan(
            context.registered,
            context.registered.significance_annotations(),
            x_levels,
            &rendered_maxima,
            base_y_range,
            &layout.projection,
            theme,
            context.fit_scope(),
        )?
    } else {
        crate::significance::plan_grouped(
            context.registered,
            context.registered.significance_annotations(),
            x_levels,
            group_levels,
            &grouped_maxima,
            crate::significance::GroupAnchors::Uniform(0.72),
            base_y_range,
            &layout.projection,
            false,
            theme,
            context.fit_scope(),
        )?
    };

    let proj = &layout.projection;
    let default_box_w = if group_active {
        (0.72 / group_levels.len() as f64).min(0.32)
    } else {
        0.5
    };
    let box_w_data = crate::elements::primary_emit::resolve_body_width_override(
        chart,
        crate::elements::ElementRole::BoxBody,
    )
    .unwrap_or(default_box_w);

    let source_rows = if let Some(supplied) = &prepared.supplied {
        supplied
            .get_outliers()
            .and_then(GroupedObservations::source_rows)
    } else {
        chart.source_row_map()
    };
    let per_point_flier = crate::elements::ops::has_primary_child_overrides(
        chart,
        crate::elements::ElementRole::Outlier,
        None,
    ) || context.operation.pick_collector.is_some();

    let sources = crate::input::samples::SampleSources::for_picking(context)?;
    let pick_supplied_value = if prepared.supplied.is_some() {
        categorical_distribution::picked_summary(context)?
    } else {
        None
    };
    let mut payload = DistributionPayload::new(layout.projection.panel_box());
    if let Some(outliers) = pick_supplied_value
        .as_ref()
        .and_then(|s| s.info().domains().get(2))
    {
        payload.outlier_domain(outliers)?;
    }
    for (i, stat) in stats.iter().enumerate() {
        let group = &sample.groups[i];
        let color_key = prepared
            .series_keys
            .get(group.group_index)
            .or_else(|| prepared.category_keys.get(group.x_index));
        let base_color =
            if let Some(key) = color_key.filter(|key| colors.index_of_key(key).is_some()) {
                colors.color_key(key)?
            } else {
                colors.color(group.hue_label.as_deref().unwrap_or(&group.label))?
            };
        let style = crate::alpha::marks::line_style(
            group.line_alpha,
            theme
                .marks
                .get_strokes()
                .get_summaries()
                .get_summary()
                .backend_style(),
        );

        let x_center_data =
            crate::plots::distribution_sample::center(&sample.groups[i], group_levels.len());
        let proj = proj.for_mark_slot(group.x_index);
        let (xc, y_med) = proj.try_project(x_center_data, stat.median)?;
        let x_edge = |sign: f64| {
            proj.try_project(x_center_data + sign * box_w_data / 2.0, stat.median)
                .map(|p| p.0)
        };
        let box_w_px = (x_edge(1.0)? - x_edge(-1.0)?).abs();

        let gk = if let Some(key) = color_key {
            Some(crate::data::GroupKey::single(key.clone()))
        } else {
            chart.resolve_mark_group_key(group.hue_label.as_deref(), None, Some(&group.label))
        };
        let agg_member = crate::elements::MemberKey::aggregate(stat.actual_group_key.clone())?;
        let group_sample_members = sources
            .as_ref()
            .map(|s| s.shared(group.observations.iter().map(|o| o.alpha.slot)))
            .transpose()?;
        let group_center_members = if let (Some(supplied), Some(value)) =
            (prepared.supplied.as_ref(), pick_supplied_value.as_ref())
        {
            let row = prepared.selected_center_rows[i];
            let domains = value.info().domains();
            let members = if let Some(rows) = supplied.flat_center_rows() {
                crate::data::SourceMembers::from_domains(&[&domains[1]], rows[row].iter().copied())?
            } else {
                crate::data::SourceMembers::from_domains(&[&domains[0]], [row])?
            };
            Some(crate::data::source::source_arc(members)?)
        } else {
            group_sample_members.clone()
        };

        // Paint nested letter-value bands without overlapping outer rectangles into inner layers:
        // - Layer 0 (innermost core) paints [layer.lower, layer.upper].
        // - Each outer layer `depth_idx >= 1` paints its independent non-overlapping lower wing
        //   [layer.lower, inner.lower] and upper wing [inner.upper, layer.upper] using their
        //   respective per-wing width ratios (no artificial 0.05 floor).
        // - Each layer is tagged with its own `(actual_group_key, level.key)` MemberKey for
        //   independent per-layer picking and editing, and carries its real source_members
        //   (shared across both wings of the same layer).
        let total = stat.layers.len();
        for depth_idx in (0..total).rev() {
            if depth_idx % 16 == 0 {
                crate::operation::checkpoint()?;
            }
            let layer = &stat.layers[depth_idx];
            let tinted = layer_tint(base_color, depth_idx, total);
            let fill = crate::alpha::marks::fill_style(
                group.fill_alpha,
                theme
                    .marks
                    .get_fills()
                    .get_bodies()
                    .get_box_body()
                    .backend_style(tinted),
            );
            let layer_member = crate::elements::MemberKey::level(layer.level.key().clone())?
                .group(stat.actual_group_key.clone());
            let layer_source_members = if let Some(supplied_val) = pick_supplied_value.as_ref() {
                if let Some(layer_domain) = supplied_val.info().domains().get(1) {
                    let orig_layer_row = stat.layer_source_rows[depth_idx];
                    Some(crate::data::source::source_arc(
                        crate::data::SourceMembers::from_domains(
                            &[layer_domain],
                            [orig_layer_row],
                        )?,
                    )?)
                } else {
                    None
                }
            } else {
                group_sample_members.clone()
            };
            let mut tag = crate::elements::primary_emit::PrimaryMarkTag::role(
                crate::elements::ElementRole::BoxBody,
            )
            .with_group(gk.clone())
            .with_member(layer_member);
            if let Some(members) = layer_source_members {
                tag = tag.with_source_members(members);
            }

            if depth_idx == 0 {
                let (_, y_lo) = proj.project(x_center_data, layer.lower);
                let (_, y_hi) = proj.project(x_center_data, layer.upper);
                proj.validate_span(
                    crate::layout::AxisSide::Left,
                    (layer.lower, layer.upper),
                    (y_lo, y_hi),
                    layer.lower < layer.upper,
                    "boxenplot core layer polygon",
                )?;
                let half_w = (box_w_px * layer.lower_width_ratio) / 2.0;
                let pts = crate::data::source::collect_source(
                    [
                        Point2D::new(xc - half_w, y_lo),
                        Point2D::new(xc - half_w, y_hi),
                        Point2D::new(xc + half_w, y_hi),
                        Point2D::new(xc + half_w, y_lo),
                    ]
                    .into_iter()
                    .map(Ok),
                )?;
                payload.polygon_tagged(pts, fill, tag)?;
            } else {
                let inner = &stat.layers[depth_idx - 1];
                // Lower wing: [layer.lower, inner.lower]
                if layer.lower < inner.lower || layer.lower_coincident {
                    let (_, y_lo) = proj.project(x_center_data, layer.lower);
                    let (_, y_in_lo) = proj.project(x_center_data, inner.lower);
                    proj.validate_span(
                        crate::layout::AxisSide::Left,
                        (layer.lower, inner.lower),
                        (y_lo, y_in_lo),
                        layer.lower < inner.lower,
                        "boxenplot lower wing polygon",
                    )?;
                    let half_w = (box_w_px * layer.lower_width_ratio) / 2.0;
                    let pts = crate::data::source::collect_source(
                        [
                            Point2D::new(xc - half_w, y_lo),
                            Point2D::new(xc - half_w, y_in_lo),
                            Point2D::new(xc + half_w, y_in_lo),
                            Point2D::new(xc + half_w, y_lo),
                        ]
                        .into_iter()
                        .map(Ok),
                    )?;
                    payload.polygon_tagged(pts, fill.clone(), tag.clone())?;
                }
                // Upper wing: [inner.upper, layer.upper]
                if inner.upper < layer.upper || layer.upper_coincident {
                    let (_, y_in_hi) = proj.project(x_center_data, inner.upper);
                    let (_, y_hi) = proj.project(x_center_data, layer.upper);
                    proj.validate_span(
                        crate::layout::AxisSide::Left,
                        (inner.upper, layer.upper),
                        (y_in_hi, y_hi),
                        inner.upper < layer.upper,
                        "boxenplot upper wing polygon",
                    )?;
                    let half_w = (box_w_px * layer.upper_width_ratio) / 2.0;
                    let pts = crate::data::source::collect_source(
                        [
                            Point2D::new(xc - half_w, y_in_hi),
                            Point2D::new(xc - half_w, y_hi),
                            Point2D::new(xc + half_w, y_hi),
                            Point2D::new(xc + half_w, y_in_hi),
                        ]
                        .into_iter()
                        .map(Ok),
                    )?;
                    payload.polygon_tagged(pts, fill, tag)?;
                }
            }
        }

        // Median line across the innermost box width.
        let inner_ratio = stat.layers.first().map_or(1.0, |l| l.lower_width_ratio);
        let med_half_w = (box_w_px * inner_ratio) / 2.0;
        let mut med_tag = crate::elements::primary_emit::PrimaryMarkTag::role(
            crate::elements::ElementRole::Median,
        )
        .with_group(gk.clone())
        .with_member(agg_member);
        if let Some(members) = group_center_members {
            med_tag = med_tag.with_source_members(members);
        }
        payload.line_tagged(
            &[
                Point2D::new(xc - med_half_w, y_med),
                Point2D::new(xc + med_half_w, y_med),
            ],
            &style,
            med_tag,
        )?;

        // Outliers strictly outside the outermost letter-value layer.
        if spec.show_fliers && !stat.fliers.is_empty() {
            let flier_style = chart.point_style(
                theme,
                theme.marks.get_neutral_paints().get_box_flier().as_rgb(),
                theme.marks.get_points().get_radii().get_box_flier(),
            );
            let flier_points =
                crate::data::source::collect_source(stat.fliers.iter().map(|flier| {
                    let (x_px, y_px) = proj.project(x_center_data, flier.value);
                    Ok(Point2D::new(x_px, y_px))
                }))?;
            payload.scatter_tagged(
                flier_points,
                &flier_style,
                stat.fliers.iter().map(|flier| flier.alpha),
                crate::elements::primary_emit::PrimaryMarkTag::role(
                    crate::elements::ElementRole::Outlier,
                )
                .with_group(gk.clone()),
                source_rows,
                per_point_flier,
            )?;
        }
    }

    let mut result = payload.retain(layout, context)?;
    result.significance = Some(significance);
    Ok(result)
}
