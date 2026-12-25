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
        return summary::prepare_summary(chart, supplied, data);
    }

    let spec = chart.boxenplot_spec();
    let k_depth = spec.effective_k_depth();
    let position = chart.distribution_position(1)?;
    let (mut sample, categories, hue_levels) =
        crate::plots::distribution_sample::prepare_scoped(chart, data, "boxenplot", facet)?;

    let position_values = chart
        .input_ref()
        .positions()
        .map(|(p, _)| p.values().clone());
    let series_values = chart.legend_group_values();

    let mut stats = crate::data::source::collect_source(sample.groups.iter().map(
        |group| -> Result<BoxenGroupStats, Error> {
            crate::operation::checkpoint()?;
            let mut ys = crate::data::source::collect_source(
                group.observations.iter().map(|o| Ok(o.value)),
            )?;
            let computed = stats::compute_group_letter_stats(&mut ys, k_depth)?;
            let mut fliers = Vec::new();
            crate::data::source::reserve_source(&mut fliers, group.observations.len())?;
            for &obs in &group.observations {
                if stats::is_outlier(obs.value, computed.outer_lower, computed.outer_upper) {
                    fliers.push(obs);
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
            let cat_key = position_values
                .as_ref()
                .and_then(|pv| pv.position_key(slot))
                .unwrap_or_else(|| RawKey::from(group.label.as_str()));
            let actual_group_key = if let Some(series) = series_values {
                let s_key = series
                    .key_at(slot)
                    .unwrap_or_else(|| RawKey::from(group.group_label.as_deref().unwrap_or("")));
                crate::data::GroupKey::tuple(vec![cat_key, s_key])
            } else {
                crate::data::GroupKey::single(cat_key)
            };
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
        stats::assign_layer_widths(&mut stat.layers, spec.width_method)?;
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

    // When picking is active, resolve original source_members from the actual installed
    // primary layer owner on `context.registered` (never fabricating slots or IDs).
    let pick_originals =
        if context.operation.pick_collector.is_some() && chart.primary_present_spec() {
            let owner = crate::orchestrator::science::primary(
                context.registered,
                &context.registered.scope.panel_path(),
            )?;
            Some(chart.primary_layer_data(&owner.declaration()))
        } else {
            None
        };
    let pick_supplied_value =
        if let (Some(originals), Some(_)) = (pick_originals.as_ref(), prepared.supplied.as_ref()) {
            Some(crate::data::select_value(
                originals,
                crate::data::DataRole::Summary.into(),
            )?)
        } else {
            None
        };
    let pick_sample_value =
        if let (Some(originals), None) = (pick_originals.as_ref(), prepared.supplied.as_ref()) {
            Some(crate::data::select_value(
                originals,
                crate::data::DataRole::Value.into(),
            )?)
        } else {
            None
        };

    let mut payload = DistributionPayload::new(layout.projection.panel_box());
    for (i, stat) in stats.iter().enumerate() {
        let group = &sample.groups[i];
        let base_color = if prepared.supplied.is_some() {
            if !prepared.series_keys.is_empty() {
                let sk = &prepared.series_keys[group.group_index];
                if colors.index_of_key(sk).is_some() {
                    colors.color_key(sk)?
                } else {
                    colors.color(group.hue_label.as_deref().unwrap_or(&group.label))?
                }
            } else if let Some(ck) = prepared.category_keys.get(group.x_index) {
                if colors.index_of_key(ck).is_some() {
                    colors.color_key(ck)?
                } else {
                    colors.color(&group.label)?
                }
            } else {
                colors.color(group.hue_label.as_deref().unwrap_or(&group.label))?
            }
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

        let gk = chart.resolve_mark_group_key(group.hue_label.as_deref(), None, Some(&group.label));
        let agg_member = crate::elements::MemberKey::aggregate(stat.actual_group_key.clone())?;

        // Build real source_members for this group when picking is active:
        // - Supplied LetterValues: center points to its actual center record (or all repeated
        //   input rows for flat LetterValues::new), and each layer points to its actual layer row.
        // - Sampled Boxenplot: median and all layers of the group share one Arc<SourceMembers>
        //   containing the group's actual valid observations.
        let (group_sample_members, group_center_members) =
            if let (Some(supplied), Some(supplied_val)) =
                (prepared.supplied.as_ref(), pick_supplied_value.as_ref())
            {
                let orig_center_row = prepared.selected_center_rows[i];
                let domains = supplied_val.info().domains();
                let center_m = if let Some(flat_rows) = supplied.flat_center_rows() {
                    if let Some(layer_domain) = domains.get(1) {
                        Some(crate::data::source::source_arc(
                            crate::data::SourceMembers::from_domains(
                                &[layer_domain],
                                flat_rows[orig_center_row].iter().copied(),
                            )?,
                        )?)
                    } else {
                        None
                    }
                } else if let Some(center_domain) = domains.first() {
                    Some(crate::data::source::source_arc(
                        crate::data::SourceMembers::from_domains(
                            &[center_domain],
                            [orig_center_row],
                        )?,
                    )?)
                } else {
                    None
                };
                (None, center_m)
            } else if let Some(sample_val) = pick_sample_value.as_ref() {
                let shared =
                    crate::data::source::source_arc(crate::data::SourceMembers::from_slots(
                        &[sample_val],
                        group.observations.iter().map(|obs| obs.alpha.slot),
                    )?)?;
                (Some(std::sync::Arc::clone(&shared)), Some(shared))
            } else {
                (None, None)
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
        .with_member(agg_member.clone());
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
