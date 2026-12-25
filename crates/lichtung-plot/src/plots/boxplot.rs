//! `lichtung-plot::plots::boxplot` — box-and-whisker plot.
//!
//! Supports both sampled observations (configurable quartile methods, observed
//! IQR / theoretical fence / percentile whiskers, zero-IQR `auto_range`,
//! asymptotic and seeded bootstrap notches, independent mean marks, and
//! outlier display / 3-IQR classification) and caller-supplied [`BoxSummary`]
//! without sample re-estimation.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::too_many_lines
)]

use crate::Error;

use crate::builder::PlotDescription;
use crate::data::{GroupedObservations, PlotData, RawKey};
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::plots::categorical_distribution::{self, DistributionPayload, PreparedDistribution};
use crate::plots::distribution_sample::DistributionObservation;
use crate::plots::{BoxSummary, RawOverlay};
use crate::render::backend::Point2D;
use crate::spec::{BoxFliers, BoxMeanStyle, BoxNotch, BoxplotSpec, PlotMeasureContext, PointShape};
use crate::stats::cell::{CellKey, FacetIdentity};

mod result;
mod stats;
mod summary;

/// An identified outlier observation paired with its authored-unit 3-IQR far classification.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BoxOutlier {
    pub(crate) obs: DistributionObservation,
    pub(crate) far: bool,
}

#[derive(Debug)]
pub(crate) struct BoxStats {
    pub(crate) fences: Option<(f64, f64)>,
    pub(crate) x_index: usize,
    pub(crate) group_index: usize,
    pub(crate) lo_whisker: f64,
    pub(crate) q1: f64,
    pub(crate) median: f64,
    pub(crate) q3: f64,
    pub(crate) hi_whisker: f64,
    pub(crate) mean: Option<f64>,
    pub(crate) notch: Option<(f64, f64)>,
    pub(crate) draw_notch: bool,
    pub(crate) fliers: Vec<BoxOutlier>,
}

#[derive(Debug)]
pub(crate) struct PreparedBoxplot {
    pub(crate) sample: crate::plots::distribution_sample::DistributionSample,
    pub(crate) stats: Vec<BoxStats>,
    pub(crate) unit: Option<crate::units::Unit>,
    pub(crate) range: (f64, f64),
    pub(crate) supplied: Option<BoxSummary>,
    pub(crate) selected_rows: Vec<usize>,
    pub(crate) category_keys: Vec<RawKey>,
    pub(crate) series_keys: Vec<RawKey>,
}

pub(crate) fn compute_display_range(
    stats: &[BoxStats],
    spec: &BoxplotSpec,
    overlay_visible: bool,
) -> (f64, f64) {
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    for stat in stats {
        y_min = y_min.min(stat.lo_whisker).min(stat.q1).min(stat.median);
        y_max = y_max.max(stat.hi_whisker).max(stat.q3).max(stat.median);
        if stat.draw_notch {
            if let Some((n_lo, n_hi)) = stat.notch {
                y_min = y_min.min(n_lo);
                y_max = y_max.max(n_hi);
            }
        }
        if spec.show_means {
            if let Some(m) = stat.mean {
                y_min = y_min.min(m);
                y_max = y_max.max(m);
            }
        }
        if !overlay_visible && spec.show_fliers() {
            for flier in &stat.fliers {
                y_min = y_min.min(flier.obs.value);
                y_max = y_max.max(flier.obs.value);
            }
        }
    }
    (y_min, y_max)
}

fn facet_identity(chart: &PlotDescription, data: PlotData<'_, '_>) -> Result<FacetIdentity, Error> {
    let (row, column, wrap, _) = chart.facet_columns();
    let mut identity = Vec::new();
    for facet_column in [row, column, wrap].into_iter().flatten() {
        let values = crate::data::strict_strings(data, facet_column, "boxplot facet identity")?;
        let level = values
            .first()
            .ok_or_else(|| Error::Data("boxplot facet cell contains no observations".into()))?;
        if values.iter().any(|value| value != level) {
            return Err(Error::Data(
                "boxplot facet preparation mixed multiple levels in one panel".into(),
            ));
        }
        let crate::data::DataColumn::Category(source) = data.column(facet_column)? else {
            return Err(Error::Data(
                "boxplot facet column is not categorical".into(),
            ));
        };
        let key = source
            .key_for_level(level)
            .ok_or_else(|| Error::Data("boxplot facet level has no original key".into()))?;
        crate::data::source::reserve_source(&mut identity, 1)?;
        identity.push((source.original_field(), key));
    }
    Ok(FacetIdentity(identity))
}

pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let PreparedDistribution::Boxplot(prepared) = categorical_distribution::retained(
        registered.map(|registered| registered.family.as_ref()),
    )?
    else {
        return Err(Error::Render(
            "Boxplot intrinsic requires prepared summaries".into(),
        ));
    };
    let sample = &prepared.sample;
    let spec = chart.boxplot_spec();
    let x_levels = &registered
        .expect("prepared Boxplot occurrence")
        .axes
        .groups(0)
        .expect("prepared distribution categories")
        .raw;
    if x_levels.is_empty() || prepared.stats.len() != sample.groups.len() {
        return Err(Error::Render(
            "Boxplot summary and populated groups differ".into(),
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
    let overlay = chart.raw_overlay_spec();
    let point_style = if overlay.is_visible() {
        chart.distribution_point_style(theme, theme.marks.get_points().get_raw_overlay(), (0, 0, 0))
    } else {
        chart.point_style(
            theme,
            theme.marks.get_neutral_paints().get_box_flier().as_rgb(),
            theme.marks.get_points().get_radii().get_box_flier(),
        )
    };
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
                "Boxplot summary is outside its prepared category slot".into(),
            ));
        }
        let center = crate::plots::distribution_sample::center(group, group_count);
        let offset = center - (group.x_index as f64 + 0.5);
        let half = thickness / 2.0;
        let left_room = 0.5 + offset - half;
        let right_room = 0.5 - offset - half;
        if left_room <= 0.0 || right_room <= 0.0 {
            return Err(Error::Render(
                "Boxplot body exceeds prepared category slot".into(),
            ));
        }
        pitch = pitch.max((1.0 / 1024.0) / thickness);
        if let Some(ink) = body {
            pitch = pitch.max((-ink.left).max(0.0) / left_room);
            pitch = pitch.max(ink.right.max(0.0) / right_room);
        }
        if summary > 0.0 {
            // The median spans the complete box; its independently resolved
            // stroke may remain visible when the body has no painted ink.
            pitch = pitch.max((summary / 2.0) / left_room);
            pitch = pitch.max((summary / 2.0) / right_room);
        }
        let observations = if overlay.is_visible() {
            group.observations.as_slice()
        } else {
            &[]
        };
        let fliers = if !overlay.is_visible() && spec.show_fliers() {
            stat.fliers.as_slice()
        } else {
            &[]
        };
        let points = observations.iter().chain(fliers.iter().map(|f| &f.obs));
        if let Some(ink) = crate::alpha::marks::point_ink(
            &point_style,
            points.map(|observation| {
                let x = crate::plots::distribution_sample::overlay_x(
                    overlay,
                    center,
                    thickness,
                    observation.alpha.source_row,
                );
                (x, observation.value, observation.alpha)
            }),
        )? {
            let left = ink.ranges[0].0 - (group.x_index as f64 + 0.5);
            let right = ink.ranges[0].1 - (group.x_index as f64 + 0.5);
            pitch = pitch.max((-ink.bounds.left).max(0.0) / (0.5 + left));
            pitch = pitch.max(ink.bounds.right.max(0.0) / (0.5 - right));
            numeric = numeric.max(ink.dimensions().1);
        }
    }
    let count = u32::try_from(x_levels.len())
        .map_err(|_| Error::Render("Boxplot category count exceeds coordinate range".into()))?;
    let category_span = pitch * f64::from(count);
    if !category_span.is_finite() {
        return Err(Error::Render(
            "Boxplot category hard span overflowed".into(),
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
    chart: &crate::builder::PlotDescription,
    data: PlotData<'_, '_>,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedBoxplot, Vec<String>, Vec<String>), Error> {
    if let Some(supplied) = chart.boxplot_summary_input() {
        return summary::prepare_summary(chart, supplied, data);
    }

    let spec = chart.boxplot_spec();
    let notch_policy = spec.notch.unwrap_or(BoxNotch::None);
    let position = chart.distribution_position(1)?;
    let (mut sample, categories, hue_levels) =
        crate::plots::distribution_sample::prepare_scoped(chart, data, "boxplot", facet)?;

    let needs_cell_keys = matches!(notch_policy, BoxNotch::Bootstrap { .. });
    let facets = if needs_cell_keys {
        Some(facet_identity(chart, data)?)
    } else {
        None
    };
    let position_values = chart.input_ref().positions().map(|(pos, _)| pos.values());
    let series_values = chart.legend_group_values();

    let mut stats = crate::data::source::collect_source(sample.groups.iter().map(
        |group| -> Result<BoxStats, Error> {
            let mut ys = crate::data::source::collect_source(
                group.observations.iter().map(|o| Ok(o.value)),
            )?;
            let first_slot = group
                .observations
                .first()
                .expect("nonempty sample group")
                .alpha
                .slot;
            let pos_key = if needs_cell_keys {
                Some(
                    position_values
                        .and_then(|v| v.position_key(first_slot))
                        .ok_or_else(|| {
                            Error::Data("boxplot: category position has no original key".into())
                        })?,
                )
            } else {
                None
            };
            let series_key = if needs_cell_keys {
                series_values
                    .map(|s| {
                        s.key_at(first_slot).ok_or_else(|| {
                            Error::Data("boxplot: series level has no original key".into())
                        })
                    })
                    .transpose()?
            } else {
                None
            };
            let cell_key = match (&facets, &pos_key) {
                (Some(f), Some(p)) => Some(CellKey {
                    facets: f,
                    position: p,
                    series: series_key.as_ref(),
                }),
                _ => None,
            };
            let summary = stats::compute_box_stats(
                &mut ys,
                spec.effective_quartile_method(),
                spec.effective_whiskers(),
                spec.effective_auto_range(),
                notch_policy,
                cell_key,
            )?;
            let mut fliers = Vec::new();
            for &obs in &group.observations {
                crate::operation::check()?;
                if stats::is_outlier(obs.value, &summary) {
                    crate::data::source::push_source(
                        &mut fliers,
                        BoxOutlier {
                            obs,
                            far: stats::is_far_outlier(obs.value, summary.q1, summary.q3),
                        },
                    )?;
                }
            }
            crate::data::source::sort_source_by(&mut fliers, |a, b| {
                a.obs
                    .value
                    .total_cmp(&b.obs.value)
                    .then_with(|| a.obs.alpha.slot.cmp(&b.obs.alpha.slot))
            })?;
            Ok(BoxStats {
                fences: summary.fences,
                x_index: group.x_index,
                group_index: group.group_index,
                lo_whisker: summary.lo_whisker,
                q1: summary.q1,
                median: summary.median,
                q3: summary.q3,
                hi_whisker: summary.hi_whisker,
                mean: Some(summary.mean),
                notch: summary.notch,
                draw_notch: summary.notch.is_some(),
                fliers,
            })
        },
    ))?;

    if let Some(convert) = &position {
        for stat in &mut stats {
            let mut lo_f = stat.fences.map_or(stat.lo_whisker, |f| f.0);
            let mut hi_f = stat.fences.map_or(stat.hi_whisker, |f| f.1);
            super::distribution_units::summary(
                convert,
                &mut stat.median,
                [
                    (&mut stat.q1, &mut stat.q3),
                    (&mut stat.lo_whisker, &mut stat.hi_whisker),
                    (&mut lo_f, &mut hi_f),
                ],
            )?;
            if stat.fences.is_some() {
                stat.fences = Some((lo_f, hi_f));
            }
            if let Some(mean) = &mut stat.mean {
                *mean = convert.convert(*mean)?;
            }
            if let Some((n_lo, n_hi)) = &mut stat.notch {
                (*n_lo, *n_hi) = convert.convert_interval((*n_lo, *n_hi))?;
            }
            for flier in &mut stat.fliers {
                flier.obs.value = convert.convert(flier.obs.value)?;
            }
            // Maintain displayed ascending paint order while keeping each outlier's
            // authored-unit far-outlier classification paired with its observation.
            crate::data::source::sort_source_by(&mut stat.fliers, |a, b| {
                a.obs
                    .value
                    .total_cmp(&b.obs.value)
                    .then_with(|| a.obs.alpha.slot.cmp(&b.obs.alpha.slot))
            })?;
        }
        sample.convert_observations(convert)?;
    }

    let overlay_visible = chart.raw_overlay_spec().is_visible();
    let (mut y_min, mut y_max) = compute_display_range(&stats, spec, overlay_visible);
    if overlay_visible {
        for group in &sample.groups {
            for obs in &group.observations {
                y_min = y_min.min(obs.value);
                y_max = y_max.max(obs.value);
            }
        }
    }

    Ok((
        PreparedBoxplot {
            sample,
            stats,
            unit: position.map(|convert| convert.target().clone()),
            range: (y_min, y_max),
            supplied: None,
            selected_rows: Vec::new(),
            category_keys: Vec::new(),
            series_keys: Vec::new(),
        },
        categories,
        hue_levels,
    ))
}

impl PreparedBoxplot {
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::alpha::AlphaUnitKind;
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let fill = theme.marks.get_fills().get_bodies().get_box_body();
        let overlay = chart.raw_overlay_spec();
        let spec = chart.boxplot_spec();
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
            if overlay == RawOverlay::Hidden {
                if spec.show_fliers() {
                    let point = chart.legend_point_style(
                        theme,
                        (0, 0, 0),
                        theme.marks.get_points().get_radii().get_box_flier(),
                    );
                    for flier in &stat.fliers {
                        guide.point(
                            AlphaGlyphRole::Outlier,
                            flier.obs.alpha,
                            point.clone(),
                            false,
                        )?;
                    }
                }
            } else {
                let point = chart.legend_distribution_point_style(
                    theme,
                    theme.marks.get_points().get_raw_overlay(),
                    (0, 0, 0),
                );
                for observation in &group.observations {
                    guide.point(
                        AlphaGlyphRole::RawOverlay,
                        observation.alpha,
                        point.clone(),
                        false,
                    )?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let PreparedDistribution::Boxplot(prepared) =
        categorical_distribution::retained(Some(context.family()?))?
    else {
        return Err(Error::Render("boxplot requires retained box summaries".into()).into());
    };
    let theme = request;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let sample = &prepared.sample;
    let stats = &prepared.stats;
    let spec = chart.boxplot_spec();
    let x_levels = &context
        .registered
        .axes
        .groups(0)
        .expect("prepared distribution categories")
        .raw;
    let group_levels = &sample.group_levels;
    let group_active = !group_levels.is_empty();
    let base_y_range = layout.projection.y_range();
    let overlay = chart.raw_overlay_spec();
    let mut rendered_maxima =
        crate::data::source::collect_source((0..x_levels.len()).map(|_| Ok(f64::NEG_INFINITY)))?;
    let mut grouped_maxima = crate::data::source::collect_source((0..x_levels.len()).map(|_| {
        crate::data::source::collect_source(
            (0..group_levels.len().max(1)).map(|_| Ok(f64::NEG_INFINITY)),
        )
    }))?;
    for (i, stat) in stats.iter().enumerate() {
        let mut maximum = stat.hi_whisker.max(stat.q3);
        if stat.draw_notch {
            if let Some((_, n_hi)) = stat.notch {
                maximum = maximum.max(n_hi);
            }
        }
        if spec.show_means {
            if let Some(m) = stat.mean {
                maximum = maximum.max(m);
            }
        }
        if overlay.is_visible() {
            for obs in &sample.groups[i].observations {
                maximum = maximum.max(obs.value);
            }
        } else if spec.show_fliers() {
            for flier in &stat.fliers {
                maximum = maximum.max(flier.obs.value);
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
    let per_point_raw = crate::elements::ops::has_primary_child_overrides(
        chart,
        crate::elements::ElementRole::RawPoint,
        None,
    ) || context.operation.pick_collector.is_some();

    let sources = crate::input::samples::SampleSources::for_picking(context)?;
    let summary = if prepared.supplied.is_some() {
        categorical_distribution::picked_summary(context)?
    } else {
        None
    };
    let mut payload = DistributionPayload::new(layout.projection.panel_box());
    if let Some(outliers) = summary.as_ref().and_then(|s| s.info().domains().get(1)) {
        payload.outlier_domain(outliers)?;
    }
    for (i, stat) in stats.iter().enumerate() {
        let group = &sample.groups[i];
        let color_key = if prepared.supplied.is_some() {
            let row = prepared.selected_rows[i];
            payload.supplied_aggregate(chart, row, summary.as_ref())?;
            prepared
                .series_keys
                .get(group.group_index)
                .or_else(|| prepared.category_keys.get(group.x_index))
        } else {
            payload.aggregate(chart, sources.as_ref(), &group.observations)?;
            None
        };
        let color = if let Some(key) = color_key.filter(|key| colors.index_of_key(key).is_some()) {
            colors.color_key(key)?
        } else {
            colors.color(group.hue_label.as_deref().unwrap_or(&group.label))?
        };
        let fill = crate::alpha::marks::fill_style(
            group.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_bodies()
                .get_box_body()
                .backend_style(color),
        );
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
        let (xc, _) = proj.try_project(x_center_data, stat.median)?;
        let x_edge = |sign: f64| {
            proj.try_project(x_center_data + sign * box_w_data / 2., stat.median)
                .map(|p| p.0)
        };
        let box_w_px = (x_edge(1.)? - x_edge(-1.)?).abs();
        let half_w = box_w_px / 2.0;
        let (_, y_lo) = proj.project(x_center_data, stat.lo_whisker);
        let (_, y_q1) = proj.project(x_center_data, stat.q1);
        let (_, y_med) = proj.project(x_center_data, stat.median);
        let (_, y_q3) = proj.project(x_center_data, stat.q3);
        let (_, y_hi) = proj.project(x_center_data, stat.hi_whisker);
        for (source, projected, context) in [
            ((stat.q1, stat.q3), (y_q1, y_q3), "boxplot polygon"),
            (
                (stat.lo_whisker, stat.q1),
                (y_lo, y_q1),
                "boxplot lower whisker",
            ),
            (
                (stat.q3, stat.hi_whisker),
                (y_q3, y_hi),
                "boxplot upper whisker",
            ),
        ] {
            proj.validate_span(
                crate::layout::AxisSide::Left,
                source,
                projected,
                source.0 < source.1,
                context,
            )?;
        }

        let gk = if let Some(key) = color_key {
            Some(crate::data::GroupKey::single(key.clone()))
        } else {
            chart.resolve_mark_group_key(group.hue_label.as_deref(), None, Some(&group.label))
        };

        // Box polygon (plain or notched without clamping to [q1, q3]).
        let median_half_w = if stat.draw_notch {
            if let Some((n_lo, n_hi)) = stat.notch {
                let (_, y_n_lo) = proj.project(x_center_data, n_lo);
                let (_, y_n_hi) = proj.project(x_center_data, n_hi);
                let waist = box_w_px * 0.25;
                let pts = crate::data::source::collect_source(
                    [
                        Point2D::new(xc - half_w, y_q1),
                        Point2D::new(xc - half_w, y_n_lo),
                        Point2D::new(xc - waist, y_med),
                        Point2D::new(xc - half_w, y_n_hi),
                        Point2D::new(xc - half_w, y_q3),
                        Point2D::new(xc + half_w, y_q3),
                        Point2D::new(xc + half_w, y_n_hi),
                        Point2D::new(xc + waist, y_med),
                        Point2D::new(xc + half_w, y_n_lo),
                        Point2D::new(xc + half_w, y_q1),
                    ]
                    .into_iter()
                    .map(Ok),
                )?;
                payload.polygon_tagged(
                    pts,
                    fill,
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::BoxBody,
                    )
                    .with_group(gk.clone()),
                )?;
                waist
            } else {
                half_w
            }
        } else {
            let pts = crate::data::source::collect_source(
                [
                    Point2D::new(xc - half_w, y_q1),
                    Point2D::new(xc - half_w, y_q3),
                    Point2D::new(xc + half_w, y_q3),
                    Point2D::new(xc + half_w, y_q1),
                ]
                .into_iter()
                .map(Ok),
            )?;
            payload.polygon_tagged(
                pts,
                fill,
                crate::elements::primary_emit::PrimaryMarkTag::role(
                    crate::elements::ElementRole::BoxBody,
                )
                .with_group(gk.clone()),
            )?;
            half_w
        };

        // Median line.
        payload.line_tagged(
            &[
                Point2D::new(xc - median_half_w, y_med),
                Point2D::new(xc + median_half_w, y_med),
            ],
            &style,
            crate::elements::primary_emit::PrimaryMarkTag::role(
                crate::elements::ElementRole::Median,
            )
            .with_group(gk.clone()),
        )?;

        // Whiskers (Upper and Lower scientific sides).
        payload.line_tagged(
            &[Point2D::new(xc, y_q3), Point2D::new(xc, y_hi)],
            &style,
            crate::elements::primary_emit::PrimaryMarkTag::role(
                crate::elements::ElementRole::Whisker,
            )
            .with_side(crate::elements::ElementSide::Upper)
            .with_group(gk.clone()),
        )?;
        payload.line_tagged(
            &[Point2D::new(xc, y_q1), Point2D::new(xc, y_lo)],
            &style,
            crate::elements::primary_emit::PrimaryMarkTag::role(
                crate::elements::ElementRole::Whisker,
            )
            .with_side(crate::elements::ElementSide::Lower)
            .with_group(gk.clone()),
        )?;
        let cap = box_w_px * 0.3;
        payload.line_tagged(
            &[Point2D::new(xc - cap, y_hi), Point2D::new(xc + cap, y_hi)],
            &style,
            crate::elements::primary_emit::PrimaryMarkTag::role(
                crate::elements::ElementRole::WhiskerCap,
            )
            .with_side(crate::elements::ElementSide::Upper)
            .with_group(gk.clone()),
        )?;
        payload.line_tagged(
            &[Point2D::new(xc - cap, y_lo), Point2D::new(xc + cap, y_lo)],
            &style,
            crate::elements::primary_emit::PrimaryMarkTag::role(
                crate::elements::ElementRole::WhiskerCap,
            )
            .with_side(crate::elements::ElementSide::Lower)
            .with_group(gk.clone()),
        )?;

        // Independent group mean mark (point or dashed line).
        if spec.show_means {
            if let Some(mean_v) = stat.mean {
                let (_, y_mean) = proj.project(x_center_data, mean_v);
                match spec.mean_style {
                    BoxMeanStyle::Point => {
                        let mut mean_pt_style = chart.point_style(
                            theme,
                            theme.marks.get_neutral_paints().get_box_flier().as_rgb(),
                            theme.marks.get_points().get_radii().get_box_flier(),
                        );
                        mean_pt_style.shape = PointShape::Diamond;
                        if let Some(alpha) = group.line_alpha {
                            mean_pt_style.color = mean_pt_style.color.with_alpha(alpha.alpha);
                        }
                        payload.aggregate_point(
                            Point2D::new(xc, y_mean),
                            mean_pt_style,
                            crate::elements::primary_emit::PrimaryMarkTag::role(
                                crate::elements::ElementRole::Mean,
                            )
                            .with_group(gk.clone()),
                        )?;
                    }
                    BoxMeanStyle::Line => {
                        let mut mean_line = style.clone();
                        mean_line.pattern = crate::style::LinePattern::MediumDash;
                        payload.line_tagged(
                            &[
                                Point2D::new(xc - half_w, y_mean),
                                Point2D::new(xc + half_w, y_mean),
                            ],
                            &mean_line,
                            crate::elements::primary_emit::PrimaryMarkTag::role(
                                crate::elements::ElementRole::Mean,
                            )
                            .with_group(gk.clone()),
                        )?;
                    }
                }
            }
        }

        // Outliers (hidden independently via show_fliers / BoxFliers::None,
        // or classified into mild vs 3-IQR far outliers via BoxFliers::Classified).
        if overlay == RawOverlay::Hidden && spec.show_fliers() && !stat.fliers.is_empty() {
            let flier_style = chart.point_style(
                theme,
                theme.marks.get_neutral_paints().get_box_flier().as_rgb(),
                theme.marks.get_points().get_radii().get_box_flier(),
            );
            let classified = spec.fliers == BoxFliers::Classified;
            let mut batches = [(Vec::new(), Vec::new()), (Vec::new(), Vec::new())];
            for flier in &stat.fliers {
                crate::operation::check()?;
                let (points, alphas) = &mut batches[usize::from(classified && flier.far)];
                let (x_px, y_px) = proj.project(x_center_data, flier.obs.value);
                crate::data::source::push_source(points, Point2D::new(x_px, y_px))?;
                crate::data::source::push_source(alphas, flier.obs.alpha)?;
            }
            for (index, (points, alphas)) in batches.into_iter().enumerate() {
                if points.is_empty() {
                    continue;
                }
                let mut style = flier_style.clone();
                if index == 1 {
                    style.shape = PointShape::Diamond;
                    style.radius = style.radius.saturating_add(1);
                }
                payload.scatter_tagged(
                    points,
                    &style,
                    alphas.into_iter(),
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::Outlier,
                    )
                    .with_group(gk.clone()),
                    source_rows,
                    per_point_flier,
                )?;
            }
        }
    }
    if overlay.is_visible() {
        for group in &sample.groups {
            let proj = proj.for_mark_slot(group.x_index);
            let center = crate::plots::distribution_sample::center(group, group_levels.len());
            let points = crate::data::source::collect_source(group.observations.iter().map(
                |observation| {
                    let x = crate::plots::distribution_sample::overlay_x(
                        overlay,
                        center,
                        box_w_data,
                        observation.alpha.source_row,
                    );
                    let (x, y) = proj.project(x, observation.value);
                    Ok(Point2D::new(x, y))
                },
            ))?;
            let gk =
                chart.resolve_mark_group_key(group.hue_label.as_deref(), None, Some(&group.label));
            payload.scatter_tagged(
                points,
                &chart.distribution_point_style(
                    theme,
                    theme.marks.get_points().get_raw_overlay(),
                    colors.color(group.hue_label.as_deref().unwrap_or(&group.label))?,
                ),
                group
                    .observations
                    .iter()
                    .map(|observation| observation.alpha),
                crate::elements::primary_emit::PrimaryMarkTag::role(
                    crate::elements::ElementRole::RawPoint,
                )
                .with_group(gk),
                source_rows,
                per_point_raw,
            )?;
        }
    }
    let mut result = payload.retain(layout, context)?;
    result.significance = Some(significance);
    Ok(result)
}
