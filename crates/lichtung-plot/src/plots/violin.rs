//! `lichtung-plot::plots::violin` — violin plot (KDE + box overlay).
//!
//! Groups the data by `x_col` (categorical) and draws a violin
//! per group: a kernel density estimate (KDE) curve mirrored
//! around the category's vertical axis, with the existing
//! boxplot's Q1/median/Q3 box overlaid on top.
//!
//! KDE and quantiles are display geometry; the plot performs no inferential
//! test.
//! The KDE uses the group's fitted kernel and bandwidth. The quartiles
//! and whiskers use the original sample values.
//!
//! Explicit pairwise comparisons are rendered as stacked brackets above their
//! named categorical groups. Omnibus results are not interpreted as pairs.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::redundant_closure_for_method_calls
)]

mod measure;
pub(crate) mod precomputed;

use crate::Error;

use super::kde::evaluate_fitted;
use crate::builder::PlotDescription;
use crate::data::PlotData;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::plots::categorical_distribution::{self, DistributionPayload, PreparedDistribution};
use crate::render::backend::Point2D;
use crate::spec::PlotMeasureContext;
use crate::stats::distribution::kde_support_range;

pub(crate) mod raincloud_result;
pub(crate) mod result;

#[derive(Debug, PartialEq)]
struct ViolinSummary {
    q1: f64,
    median: f64,
    q3: f64,
    lo_whisker: f64,
    hi_whisker: f64,
    lo_fence: f64,
    hi_fence: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DistributionLayout {
    Mirrored,
    Raincloud,
}

#[derive(Debug)]
struct ViolinDensity {
    summary: ViolinSummary,
    densities: Vec<f64>,
    maximum: f64,
    bandwidth: f64,
}

impl ViolinDensity {
    fn display_values(&self) -> impl DoubleEndedIterator<Item = f64> + ExactSizeIterator + '_ {
        crate::stats::distribution::closed_density(&self.densities)
    }
}

#[derive(Debug)]
pub(crate) struct PreparedViolin {
    pub(crate) sample: crate::plots::distribution_sample::DistributionSample,
    pub(crate) support_range: (f64, f64),
    grid: Vec<f64>,
    densities: Vec<ViolinDensity>,
    measure: Option<Box<super::distribution_units::Measure>>,
}

impl PreparedViolin {
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::alpha::AlphaUnitKind;
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let raincloud = chart.kind() == crate::plots::PlotKind::Raincloud;
        let fill = theme.marks.get_fills().get_bodies().get_violin_body();
        let point = chart.legend_distribution_point_style(
            theme,
            if raincloud {
                theme.marks.get_points().get_mandatory_strip()
            } else {
                theme.marks.get_points().get_raw_overlay()
            },
            (0, 0, 0),
        );
        for group in &self.sample.groups {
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
            if !raincloud {
                guide.line(
                    AlphaGlyphRole::Summary,
                    AlphaUnitKind::Aggregate,
                    unit.clone(),
                    group.line_alpha,
                    theme
                        .marks
                        .get_strokes()
                        .get_summaries()
                        .get_summary()
                        .backend_style(),
                    false,
                )?;
            }
            guide.line(
                AlphaGlyphRole::Median,
                AlphaUnitKind::Aggregate,
                unit,
                group.line_alpha,
                theme
                    .marks
                    .get_strokes()
                    .get_summaries()
                    .get_median()
                    .backend_style(),
                false,
            )?;
            if raincloud || chart.raw_overlay_spec().is_visible() {
                let role = if raincloud {
                    AlphaGlyphRole::MandatoryStrip
                } else {
                    AlphaGlyphRole::RawOverlay
                };
                for observation in &group.observations {
                    guide.point(role, observation.alpha, point.clone(), false)?;
                }
            }
        }
        Ok(())
    }
}

/// The strip's occupied physical width and the final IQR-box separation use
/// the complete resolved point/box stroke, not the historical 2px point hint.
pub(crate) fn raincloud_strip_pitch(
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
    point: Option<crate::render::geometry::GeometryBox>,
) -> Result<f64, Error> {
    let left = point.map_or(0.0, |ink| (-ink.left).max(0.0));
    let right = point.map_or(0.0, |ink| ink.right.max(0.0));
    let box_right = crate::render::geometry::rectangular_fill_ink_bounds(
        &theme
            .marks
            .get_fills()
            .get_bodies()
            .get_inner_summary()
            .backend_style(),
    )?
    .map_or(0.0, |ink| ink.right.max(0.0));
    Ok(((left + right) / (0.22 * width)).max((box_right + 1.0 / 1024.0) / (0.14 * width)))
}

/// Sampled Violin and Raincloud retain the same group centers and box/cloud
/// grammar consumed by their selected polygons, without KDE-vertex counting.
pub(crate) fn intrinsic_body_minimum(
    chart: &PlotDescription,
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let PreparedDistribution::Violin(prepared) = categorical_distribution::retained(
        registered.map(|registered| registered.family.as_ref()),
    )?
    else {
        return Err(Error::Render(
            "sampled distribution intrinsic requires retained KDE groups".into(),
        ));
    };
    let sample = &prepared.sample;
    let x_levels = &registered
        .expect("prepared sampled distribution occurrence")
        .axes
        .categories(0)
        .expect("prepared distribution categories")
        .raw;
    if x_levels.is_empty()
        || sample.groups.is_empty()
        || sample.groups.len() != prepared.densities.len()
    {
        return Err(Error::Render(
            "sampled distribution groups and prepared KDEs differ".into(),
        ));
    }
    let raincloud = chart.kind() == crate::plots::PlotKind::Raincloud;
    let group_levels = &sample.group_levels;
    let grouped = !group_levels.is_empty();
    let width = if grouped {
        (0.72 / group_levels.len() as f64).min(0.34)
    } else {
        0.8
    };
    let cloud_style = theme
        .marks
        .get_fills()
        .get_bodies()
        .get_violin_body()
        .backend_style((0, 0, 0));
    let inner_style = theme
        .marks
        .get_fills()
        .get_bodies()
        .get_inner_summary()
        .backend_style();
    let inner = crate::render::geometry::rectangular_fill_ink_bounds(&inner_style)?;
    let (_, inner_y) = crate::render::geometry::rectangular_fill_ink_outset(&inner_style)?;
    let overlay = chart.raw_overlay_spec();
    let points_visible = raincloud || overlay.is_visible();
    let role = if raincloud {
        theme.marks.get_points().get_mandatory_strip()
    } else {
        theme.marks.get_points().get_raw_overlay()
    };
    let style = chart.distribution_point_style(theme, role, (0, 0, 0));
    let mut pitch = 1.0_f64 / 1024.0;
    let mut numeric = inner_y;
    let body_half = if raincloud { 0.4 * width } else { width };
    pitch = pitch.max((1.0 / 1024.0) / body_half);
    let grow = |pitch: &mut f64,
                center: f64,
                left: f64,
                right: f64,
                ink: Option<crate::render::geometry::GeometryBox>|
     -> Result<(), Error> {
        let (left_room, right_room) = (0.5 + center + left, 0.5 - center - right);
        if left_room <= 0.0 || right_room <= 0.0 {
            return Err(Error::Render(
                "sampled distribution body exceeds its category slot".into(),
            ));
        }
        if let Some(ink) = ink {
            *pitch = pitch
                .max((-ink.left).max(0.0) / left_room)
                .max(ink.right.max(0.0) / right_room);
        }
        Ok(())
    };
    for group in &sample.groups {
        let cloud_style = crate::alpha::marks::fill_style(group.fill_alpha, cloud_style.clone());
        let cloud = crate::render::geometry::rectangular_fill_ink_bounds(&cloud_style)?;
        let (_, cloud_y) = crate::render::geometry::rectangular_fill_ink_outset(&cloud_style)?;
        numeric = numeric.max(cloud_y);
        let summary_ink =
            crate::render::geometry::line_ink_bounds(&crate::alpha::marks::line_style(
                group.line_alpha,
                theme
                    .marks
                    .get_strokes()
                    .get_summaries()
                    .get_summary()
                    .backend_style(),
            ))?;
        let median_ink =
            crate::render::geometry::line_ink_bounds(&crate::alpha::marks::line_style(
                group.line_alpha,
                theme
                    .marks
                    .get_strokes()
                    .get_summaries()
                    .get_median()
                    .backend_style(),
            ))?;
        numeric = numeric.max(median_ink.map_or(0.0, |ink| ink.top - ink.bottom));
        if !raincloud {
            numeric = numeric.max(summary_ink.map_or(0.0, |ink| ink.top - ink.bottom));
        }
        if group.x_index >= x_levels.len() || (grouped && group.group_index >= group_levels.len()) {
            return Err(Error::Render(
                "sampled distribution group exceeds prepared category slot".into(),
            ));
        }
        let center = crate::plots::distribution_sample::center(group, group_levels.len());
        let offset = center - (group.x_index as f64 + 0.5);
        let point = if points_visible {
            crate::alpha::marks::point_ink(
                &style,
                group.observations.iter().map(|observation| {
                    let x = crate::plots::distribution_sample::overlay_x(
                        overlay,
                        center,
                        width,
                        observation.alpha.source_row,
                    );
                    (x, observation.value, observation.alpha)
                }),
            )?
        } else {
            None
        };
        if raincloud {
            pitch = pitch.max(raincloud_strip_pitch(
                theme,
                width,
                point.map(|ink| ink.bounds),
            )?);
            grow(&mut pitch, offset, -0.5 * width, -0.1 * width, cloud)?;
            grow(&mut pitch, offset, -0.06 * width, 0.10 * width, inner)?;
            grow(&mut pitch, offset, -0.06 * width, 0.10 * width, median_ink)?;
        } else {
            grow(&mut pitch, offset, -0.5 * width, 0.5 * width, cloud)?;
            grow(&mut pitch, offset, -0.08 * width, 0.08 * width, inner)?;
        }
        if !raincloud {
            grow(&mut pitch, offset, -0.08 * width, 0.08 * width, summary_ink)?;
            grow(&mut pitch, offset, -0.08 * width, 0.08 * width, median_ink)?;
        }
        if let Some(ink) = point {
            numeric = numeric.max(ink.dimensions().1);
            if !raincloud && overlay.is_visible() {
                for x in [ink.ranges[0].0, ink.ranges[0].1] {
                    let offset = x - (group.x_index as f64 + 0.5);
                    grow(&mut pitch, offset, 0.0, 0.0, Some(ink.bounds))?;
                }
            }
        }
    }
    let count = u32::try_from(x_levels.len()).map_err(|_| {
        Error::Render("sampled distribution category count exceeds spatial range".into())
    })?;
    let categorical = pitch * f64::from(count);
    if !categorical.is_finite() {
        return Err(Error::Render(
            "sampled distribution category hard span overflowed".into(),
        ));
    }
    Ok((
        categorical,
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
) -> Result<(PreparedViolin, Vec<String>, Vec<String>), Error> {
    let family = if chart.kind() == crate::plots::PlotKind::Violin {
        "violin"
    } else {
        "raincloud"
    };
    let measure = super::distribution_units::Measure::new(chart, 1)?;
    let (mut sample, categories, hue_levels) =
        crate::plots::distribution_sample::prepare_scoped(chart, data, family, facet)?;
    let point_count = sample
        .groups
        .iter()
        .map(|group| group.observations.len())
        .sum();
    if chart.kind() == crate::plots::PlotKind::Raincloud {
        crate::geometry::validate_raincloud_counts(sample.groups.len(), 0, point_count)?;
        let mut source_rows = Vec::new();
        for group in &sample.groups {
            crate::data::source::reserve_source(&mut source_rows, group.observations.len())?;
            let start = source_rows.len();
            source_rows.extend(
                group
                    .observations
                    .iter()
                    .enumerate()
                    .map(|(index, observation)| (observation.alpha.source_row, start + index)),
            );
        }
        crate::data::source::sort_source_by(&mut source_rows, Ord::cmp)?;

        // Keep the former traversal's first duplicate diagnostic without a hash
        // table allocation or quadratic identity scans.
        if let Some((row, _)) = source_rows
            .windows(2)
            .filter(|pair| pair[0].0 == pair[1].0)
            .map(|pair| pair[1])
            .min_by_key(|(_, index)| *index)
        {
            return Err(Error::Data(
                format!("raincloud: duplicate source-row identity {row}").into(),
            ));
        }
    }

    let (data_y_min, data_y_max) = sample
        .groups
        .iter()
        .flat_map(|group| {
            group
                .observations
                .iter()
                .map(|observation| observation.value)
        })
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
    if data_y_min >= data_y_max
        && !matches!(
            chart.density_bandwidth_spec(),
            crate::stats::Bandwidth::Absolute(_) | crate::stats::Bandwidth::Function(_)
        )
    {
        return Err(Error::Data(
            format!("{family}: data has zero variance (all y values are equal)").into(),
        ));
    }

    let extent_groups = crate::data::source::collect_source(sample.groups.iter().map(|group| {
        crate::data::source::collect_source(group.observations.iter().map(|o| Ok(o.value)))
    }))?;

    let fit = super::kde::WidthFit::axis(chart, 1);
    let widths =
        crate::data::source::collect_source(extent_groups.iter().zip(&sample.groups).map(
            |(values, group)| {
                fit.unweighted(values, group.observations.iter().map(|o| o.alpha.slot))
                    .map_err(|e| e.with_prefix(&format!("{family}: group {:?}", group.label)))
            },
        ))?;
    let support_range = kde_support_range(
        extent_groups
            .iter()
            .map(Vec::as_slice)
            .zip(widths.iter().copied()),
        2.0,
    )?
    .ok_or_else(|| Error::Data(format!("{family}: no finite KDE support").into()))?;
    // Make both closing nodes strictly outside the observations when a
    // bandwidth extension rounds onto an actual sample at a large offset.
    let support_range = (
        support_range.0.min(data_y_min.next_down()),
        support_range.1.max(data_y_max.next_up()),
    );
    let mut grid = crate::stats::distribution::representable_grid(support_range, 64)
        .map_err(|error| error.with_prefix(family))?;
    let kernels = crate::data::source::collect_source(sample.groups.iter().map(|group| {
        crate::stats::distribution::Evaluator::prepare(chart.density_kernel_spec())
            .map_err(|e| e.with_prefix(&format!("{family}: group {:?}", group.label)))
    }))?;
    let mut densities =
        crate::data::source::collect_source(extent_groups.iter().zip(widths).enumerate().map(
            |(index, (values, bandwidth))| {
                let summary = violin_summary_with_source(values)?;
                let densities = evaluate_fitted(&kernels[index], values, &grid, bandwidth)
                    .map_err(|e| {
                        e.with_prefix(&format!("{family}: group {:?}", sample.groups[index].label))
                    })?;
                // Closure at the support boundary is a paint rule; retain the actual KDE.
                let maximum = interior_peak(&densities);
                Ok(ViolinDensity {
                    summary,
                    densities,
                    maximum,
                    bandwidth,
                })
            },
        ))?;
    complete_density_grid(&kernels, &extent_groups, &mut grid, &mut densities)?;
    if let Some(units) = measure.as_deref() {
        for density in &mut densities {
            let stat = &mut density.summary;
            super::distribution_units::summary(
                &units.position,
                &mut stat.median,
                [
                    (&mut stat.q1, &mut stat.q3),
                    (&mut stat.lo_whisker, &mut stat.hi_whisker),
                    (&mut stat.lo_fence, &mut stat.hi_fence),
                ],
            )?;
            units.densities(&grid, &mut density.densities)?;
            density.maximum = interior_peak(&density.densities);
            density.bandwidth = units.bandwidth.convert(density.bandwidth)?;
        }
        units.grid(&mut grid)?;
        sample.convert_observations(&units.position)?;
    }
    if chart.kind() == crate::plots::PlotKind::Raincloud {
        let density_count = grid
            .len()
            .checked_mul(sample.groups.len())
            .ok_or_else(|| Error::Data("raincloud density member count overflow".into()))?;
        crate::geometry::validate_raincloud_counts(
            sample.groups.len(),
            density_count,
            point_count,
        )?;
    }
    Ok((
        PreparedViolin {
            sample,
            support_range: (grid[0], grid[grid.len() - 1]),
            measure,
            grid,
            densities,
        },
        categories,
        hue_levels,
    ))
}

fn interior_peak(densities: &[f64]) -> f64 {
    densities[1..densities.len() - 1]
        .iter()
        .copied()
        .fold(0.0_f64, f64::max)
}

/// Preserve the shared nominal grid. If the common support is much wider than
/// one group's bandwidth, evaluate additional actual observation coordinates
/// for groups whose interior samples all rounded to zero. No density value or
/// display divisor is invented, and the nodes already evaluated are reused.
fn complete_density_grid(
    kernels: &[crate::stats::distribution::Evaluator],
    groups: &[Vec<f64>],
    grid: &mut Vec<f64>,
    densities: &mut [ViolinDensity],
) -> Result<(), Error> {
    let mut extra = crate::data::source::collect_source(
        groups
            .iter()
            .zip(densities.iter())
            .filter(|(_, density)| density.maximum <= 0.0)
            .map(|(values, _)| Ok(values[0])),
    )?;
    let locate = |points: &[f64], value: f64| {
        points.binary_search_by(|point| point.partial_cmp(&value).expect("finite KDE coordinate"))
    };
    crate::data::source::sort_numeric_source(&mut extra)?;
    extra.dedup_by(|left, right| f64::partial_cmp(left, right) == Some(std::cmp::Ordering::Equal));
    extra.retain(|&point| locate(grid, point).is_err());
    if !extra.is_empty() {
        let mut merged =
            crate::data::source::collect_source(grid.iter().chain(&extra).copied().map(Ok))?;
        crate::data::source::sort_numeric_source(&mut merged)?;
        for ((values, density), kernel) in groups.iter().zip(densities.iter_mut()).zip(kernels) {
            let added = evaluate_fitted(kernel, values, &extra, density.bandwidth)?;
            density.densities = crate::data::source::collect_source(merged.iter().map(|&point| {
                Ok(if let Ok(index) = locate(grid, point) {
                    density.densities[index]
                } else {
                    added[locate(&extra, point).expect("actual new KDE node")]
                })
            }))?;
            density.maximum = interior_peak(&density.densities);
        }
        *grid = merged;
    }
    if densities.iter().any(|density| density.maximum <= 0.0) {
        return Err(Error::Data(
            "categorical density cannot represent a positive interior width".into(),
        ));
    }
    Ok(())
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let retained = categorical_distribution::retained(Some(context.family()?))?;
    if let PreparedDistribution::Supplied(input) = retained {
        return precomputed::measure_marks(chart, input, context, request, layout);
    }
    let PreparedDistribution::Violin(prepared) = retained else {
        return Err(Error::Render("violin requires retained density samples".into()).into());
    };
    let distribution_layout = if chart.kind() == crate::plots::PlotKind::Violin {
        DistributionLayout::Mirrored
    } else {
        DistributionLayout::Raincloud
    };
    let theme = request;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let sample = &prepared.sample;
    let x_levels = &context
        .registered
        .axes
        .categories(0)
        .expect("prepared distribution categories")
        .raw;
    let group_levels = &sample.group_levels;
    let support_range = prepared.support_range;
    let base_display_range = layout.projection.y_range();
    let rendered_maxima =
        crate::data::source::collect_source((0..x_levels.len()).map(|_| Ok(support_range.1)))?;
    let overlay = chart.raw_overlay_spec();
    let colors = retained.resolved_colors(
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
    )?;
    let significance = if group_levels.is_empty() {
        crate::significance::plan(
            context.registered,
            context.registered.significance_annotations(),
            x_levels,
            &rendered_maxima,
            base_display_range,
            &layout.projection,
            theme,
            context.fit_scope(),
        )?
    } else {
        let mut grouped_maxima =
            crate::data::source::collect_source((0..x_levels.len()).map(|_| {
                crate::data::source::collect_source(
                    (0..group_levels.len()).map(|_| Ok(f64::NEG_INFINITY)),
                )
            }))?;
        for group in &sample.groups {
            grouped_maxima[group.x_index][group.group_index] = support_range.1;
        }
        crate::significance::plan_grouped(
            context.registered,
            context.registered.significance_annotations(),
            x_levels,
            group_levels,
            &grouped_maxima,
            0.72,
            base_display_range,
            &layout.projection,
            false,
            theme,
            context.fit_scope(),
        )?
    };
    let group_active = !group_levels.is_empty();
    let proj = &layout.projection;

    let n_grid = prepared.grid.len();
    let (support_low, support_high) = support_range;

    let mut payload = DistributionPayload::new(layout.projection.panel_box());
    for (i, group) in sample.groups.iter().enumerate() {
        let density = &prepared.densities[i];
        let summary = &density.summary;
        let grid = &prepared.grid;
        let max_d = density.maximum;

        let center_x_data = crate::plots::distribution_sample::center(group, group_levels.len());
        let default_violin_w = if group_active {
            (0.72 / group_levels.len() as f64).min(0.34)
        } else {
            0.8
        };
        let violin_w_data = crate::elements::primary_emit::resolve_body_width_override(
            chart,
            crate::elements::ElementRole::ViolinBody,
        )
        .unwrap_or(default_violin_w);

        let fill = crate::alpha::marks::fill_style(
            group.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_bodies()
                .get_violin_body()
                .backend_style(group_color(group, &colors)?),
        );
        match distribution_layout {
            DistributionLayout::Mirrored => {
                // Violin shape
                let mut pts = Vec::new();
                crate::data::source::reserve_source(&mut pts, 2 * n_grid + 1)?;
                for (gy, d) in grid.iter().zip(density.display_values()) {
                    let x_off = (d / max_d) * (violin_w_data / 2.0);
                    let (px, py) = proj.project(center_x_data + x_off, *gy);
                    pts.push(Point2D::new(px, py));
                }
                proj.validate_span(
                    crate::layout::AxisSide::Left,
                    (support_low, support_high),
                    (pts[0].y, pts[pts.len() - 1].y),
                    support_low < support_high,
                    "violin polygon support",
                )?;
                for (gy, d) in grid.iter().zip(density.display_values()).rev() {
                    let x_off = (d / max_d) * (violin_w_data / 2.0);
                    let (px, py) = proj.project(center_x_data - x_off, *gy);
                    pts.push(Point2D::new(px, py));
                }
                if !proj.has_custom_coordinates() {
                    close_mirrored_profile(&mut pts);
                }
                let gk = chart.resolve_mark_group_key(
                    group.hue_label.as_deref(),
                    None,
                    Some(&group.label),
                );
                payload.polygon_tagged(
                    pts,
                    fill,
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::ViolinBody,
                    )
                    .with_group(gk.clone()),
                )?;

                // Inner box-and-whisker mark, matching seaborn's default inner="box" cue.
                let (cx_px, _) = proj.project(center_x_data, 0.0);
                let box_half_data = crate::elements::primary_emit::resolve_body_width_override(
                    chart,
                    crate::elements::ElementRole::BoxBody,
                )
                .map_or(violin_w_data * 0.08, |w| w * 0.5);
                let box_w_px =
                    (proj.project(box_half_data, 0.0).0 - proj.project(0.0, 0.0).0).abs();
                let cap_w_px = box_w_px;
                let (_, lo_whisker_px) = proj.project(center_x_data, summary.lo_whisker);
                let (_, q1_px) = proj.project(center_x_data, summary.q1);
                let (_, q3_px) = proj.project(center_x_data, summary.q3);
                let (_, hi_whisker_px) = proj.project(center_x_data, summary.hi_whisker);
                let (_, median_px) = proj.project(center_x_data, summary.median);
                for (source, projected, context) in [
                    (
                        (summary.q1, summary.q3),
                        (q1_px, q3_px),
                        "violin box polygon",
                    ),
                    (
                        (summary.lo_whisker, summary.hi_whisker),
                        (lo_whisker_px, hi_whisker_px),
                        "violin whisker",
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
                let whisker_line = crate::alpha::marks::line_style(
                    group.line_alpha,
                    theme
                        .marks
                        .get_strokes()
                        .get_summaries()
                        .get_summary()
                        .backend_style(),
                );
                let gk = chart.resolve_mark_group_key(
                    group.hue_label.as_deref(),
                    None,
                    Some(&group.label),
                );
                payload.line_tagged(
                    &[
                        Point2D::new(cx_px, lo_whisker_px),
                        Point2D::new(cx_px, hi_whisker_px),
                    ],
                    &whisker_line,
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::Whisker,
                    )
                    .with_group(gk.clone()),
                )?;
                payload.line_tagged(
                    &[
                        Point2D::new(cx_px - cap_w_px, lo_whisker_px),
                        Point2D::new(cx_px + cap_w_px, lo_whisker_px),
                    ],
                    &whisker_line,
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::WhiskerCap,
                    )
                    .with_side(crate::elements::ElementSide::Lower)
                    .with_group(gk.clone()),
                )?;
                payload.line_tagged(
                    &[
                        Point2D::new(cx_px - cap_w_px, hi_whisker_px),
                        Point2D::new(cx_px + cap_w_px, hi_whisker_px),
                    ],
                    &whisker_line,
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::WhiskerCap,
                    )
                    .with_side(crate::elements::ElementSide::Upper)
                    .with_group(gk.clone()),
                )?;
                let box_pts = crate::data::source::collect_source(
                    [
                        Point2D::new(cx_px - box_w_px, q1_px),
                        Point2D::new(cx_px + box_w_px, q1_px),
                        Point2D::new(cx_px + box_w_px, q3_px),
                        Point2D::new(cx_px - box_w_px, q3_px),
                    ]
                    .into_iter()
                    .map(Ok),
                )?;
                let box_fill = theme
                    .marks
                    .get_fills()
                    .get_bodies()
                    .get_inner_summary()
                    .backend_style();
                payload.polygon_tagged(
                    box_pts,
                    box_fill,
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::BoxBody,
                    )
                    .with_group(gk.clone()),
                )?;

                let median_line = crate::alpha::marks::line_style(
                    group.line_alpha,
                    theme
                        .marks
                        .get_strokes()
                        .get_summaries()
                        .get_median()
                        .backend_style(),
                );
                payload.line_tagged(
                    &[
                        Point2D::new(cx_px - box_w_px, median_px),
                        Point2D::new(cx_px + box_w_px, median_px),
                    ],
                    &median_line,
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::Median,
                    )
                    .with_group(gk),
                )?;
            }
            DistributionLayout::Raincloud => {
                let baseline = center_x_data - violin_w_data * 0.10;
                let mut cloud = Vec::new();
                crate::data::source::reserve_source(&mut cloud, n_grid + 2)?;
                for (gy, density) in grid.iter().zip(density.display_values()) {
                    let offset = (density / max_d) * violin_w_data * 0.40;
                    let (x, y) = proj.project(baseline - offset, *gy);
                    cloud.push(Point2D::new(x, y));
                }
                let (baseline_high_x, baseline_high_y) = proj.project(baseline, support_high);
                let (baseline_low_x, baseline_low_y) = proj.project(baseline, support_low);
                proj.validate_span(
                    crate::layout::AxisSide::Left,
                    (support_low, support_high),
                    (baseline_low_y, baseline_high_y),
                    support_low < support_high,
                    "raincloud polygon support",
                )?;
                close_cloud(
                    &mut cloud,
                    Point2D::new(baseline_low_x, baseline_low_y),
                    Point2D::new(baseline_high_x, baseline_high_y),
                    !proj.has_custom_coordinates(),
                );
                let gk = chart.resolve_mark_group_key(
                    group.hue_label.as_deref(),
                    None,
                    Some(&group.label),
                );
                payload.polygon_tagged(
                    cloud,
                    fill,
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::ViolinBody,
                    )
                    .with_group(gk.clone()),
                )?;

                let box_center = center_x_data + violin_w_data * 0.02;
                let box_half_width = crate::elements::primary_emit::resolve_body_width_override(
                    chart,
                    crate::elements::ElementRole::BoxBody,
                )
                .map_or(violin_w_data * 0.08, |w| w * 0.5);
                let (box_left, _) = proj.project(box_center - box_half_width, 0.0);
                let (box_right, _) = proj.project(box_center + box_half_width, 0.0);
                let (_, q1) = proj.project(box_center, summary.q1);
                let (_, q3) = proj.project(box_center, summary.q3);
                let (_, median) = proj.project(box_center, summary.median);
                proj.validate_span(
                    crate::layout::AxisSide::Left,
                    (summary.q1, summary.q3),
                    (q1, q3),
                    summary.q1 < summary.q3,
                    "raincloud box polygon",
                )?;
                let gk = chart.resolve_mark_group_key(
                    group.hue_label.as_deref(),
                    None,
                    Some(&group.label),
                );
                payload.polygon_tagged(
                    crate::data::source::collect_source(
                        [
                            Point2D::new(box_left, q1),
                            Point2D::new(box_right, q1),
                            Point2D::new(box_right, q3),
                            Point2D::new(box_left, q3),
                        ]
                        .into_iter()
                        .map(Ok),
                    )?,
                    theme
                        .marks
                        .get_fills()
                        .get_bodies()
                        .get_inner_summary()
                        .backend_style(),
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::BoxBody,
                    )
                    .with_group(gk.clone()),
                )?;
                payload.line_tagged(
                    &[
                        Point2D::new(box_left, median),
                        Point2D::new(box_right, median),
                    ],
                    &crate::alpha::marks::line_style(
                        group.line_alpha,
                        theme
                            .marks
                            .get_strokes()
                            .get_summaries()
                            .get_median()
                            .backend_style(),
                    ),
                    crate::elements::primary_emit::PrimaryMarkTag::role(
                        crate::elements::ElementRole::Median,
                    )
                    .with_group(gk),
                )?;
            }
        }
    }
    if distribution_layout == DistributionLayout::Raincloud {
        let default_violin_w = if group_active {
            (0.72 / group_levels.len() as f64).min(0.34)
        } else {
            0.8
        };
        let violin_w_data = crate::elements::primary_emit::resolve_body_width_override(
            chart,
            crate::elements::ElementRole::ViolinBody,
        )
        .unwrap_or(default_violin_w);
        for (index, group) in sample.groups.iter().enumerate() {
            let center = crate::plots::distribution_sample::center(group, group_levels.len());
            let (box_right, _) = proj.project(center + violin_w_data * 0.10, 0.0);
            let (strip_left, _) = proj.project(center + violin_w_data * 0.24, 0.0);
            let (strip_right, _) = proj.project(center + violin_w_data * 0.46, 0.0);
            let color = group_color(group, &colors)?;
            let style = chart.distribution_point_style(
                theme,
                theme.marks.get_points().get_mandatory_strip(),
                color,
            );
            let point_ink = crate::alpha::marks::point_ink(
                &style,
                group
                    .observations
                    .iter()
                    .map(|observation| (0.0, observation.value, observation.alpha)),
            )?
            .map(|ink| ink.bounds);
            let point_left = point_ink.map_or(0.0, |ink| (-ink.left).max(0.0));
            let point_right = point_ink.map_or(0.0, |ink| ink.right.max(0.0));
            let box_right_ink = crate::render::geometry::rectangular_fill_ink_bounds(
                &theme
                    .marks
                    .get_fills()
                    .get_bodies()
                    .get_inner_summary()
                    .backend_style(),
            )?
            .map_or(0.0, |ink| ink.right.max(0.0));
            let strip_min = strip_left + point_left;
            let strip_max = strip_right - point_right;
            if strip_min - point_left <= box_right + box_right_ink || strip_max < strip_min {
                return Err(context.fit_scope().child(crate::layout::AddressRole::CategoricalSeriesSlot, index)?.failure(crate::layout::fit::FitKind::SpecializedGeometry,
                        "raincloud: panel is too narrow to separate the complete observation strip from the IQR box; increase width or reduce series"
                    ).into());
            }
            let points = crate::data::source::collect_source(group.observations.iter().map(
                |observation| {
                    let unit = crate::plots::distribution_sample::source_row_unit(
                        observation.alpha.source_row,
                    );
                    let x = strip_min + unit * (strip_max - strip_min);
                    let (_, y) = proj.project(center, observation.value);
                    Ok(Point2D::new(x, y))
                },
            ))?;
            let gk =
                chart.resolve_mark_group_key(group.hue_label.as_deref(), None, Some(&group.label));
            let per_pt = crate::elements::ops::has_primary_child_overrides(
                chart,
                crate::elements::ElementRole::StripPoint,
                None,
            ) || context.operation.pick_collector.is_some();
            payload.scatter_tagged(
                points,
                &style,
                group
                    .observations
                    .iter()
                    .map(|observation| observation.alpha),
                crate::elements::primary_emit::PrimaryMarkTag::role(
                    crate::elements::ElementRole::StripPoint,
                )
                .with_group(gk),
                chart.source_row_map(),
                per_pt,
            )?;
        }
    }
    if overlay.is_visible() {
        let default_violin_w = if group_active {
            (0.72 / group_levels.len() as f64).min(0.34)
        } else {
            0.8
        };
        let violin_w_data = crate::elements::primary_emit::resolve_body_width_override(
            chart,
            crate::elements::ElementRole::ViolinBody,
        )
        .unwrap_or(default_violin_w);
        for group in &sample.groups {
            let center = crate::plots::distribution_sample::center(group, group_levels.len());
            let color = group_color(group, &colors)?;
            let points = crate::data::source::collect_source(group.observations.iter().map(
                |observation| {
                    let x = crate::plots::distribution_sample::overlay_x(
                        overlay,
                        center,
                        violin_w_data,
                        observation.alpha.source_row,
                    );
                    let (x, y) = proj.project(x, observation.value);
                    Ok(Point2D::new(x, y))
                },
            ))?;
            let gk =
                chart.resolve_mark_group_key(group.hue_label.as_deref(), None, Some(&group.label));
            let per_pt = crate::elements::ops::has_primary_child_overrides(
                chart,
                crate::elements::ElementRole::RawPoint,
                None,
            ) || context.operation.pick_collector.is_some();
            payload.scatter_tagged(
                points,
                &chart.distribution_point_style(
                    theme,
                    theme.marks.get_points().get_raw_overlay(),
                    color,
                ),
                group
                    .observations
                    .iter()
                    .map(|observation| observation.alpha),
                crate::elements::primary_emit::PrimaryMarkTag::role(
                    crate::elements::ElementRole::RawPoint,
                )
                .with_group(gk),
                chart.source_row_map(),
                per_pt,
            )?;
        }
    }
    let mut result = payload.retain(layout, context)?;
    result.significance = Some(significance);
    Ok(result)
}

/// The two sides of a projected profile can coincide for many grid nodes
/// outside a group's visible density. A stroked polygon would trace that
/// zero-area tail twice. Keep one closing node at each end, including when
/// the interior has multiple modes. The scientific grid remains intact.
fn profile_span(n: usize, open: impl Fn(usize) -> bool) -> std::ops::Range<usize> {
    let Some(first) = (0..n).find(|&i| open(i)) else {
        return 0..n;
    };
    let last = (first..n).rfind(|&i| open(i)).unwrap_or(first);
    first.saturating_sub(1)..(last + 2).min(n)
}

fn close_mirrored_profile(points: &mut Vec<Point2D>) {
    let n = points.len() / 2;
    let span = profile_span(n, |i| points[i] != points[2 * n - 1 - i]);
    points.truncate(2 * n - span.start);
    points.drain(span.end..2 * n - span.end);
    points.drain(..span.start);
}

#[allow(
    clippy::float_cmp,
    reason = "exact projected coordinates define coincident edges"
)]
fn close_cloud(points: &mut Vec<Point2D>, low: Point2D, high: Point2D, cartesian: bool) {
    if !cartesian || low.x != high.x {
        points.extend([high, low]);
        return;
    }
    let span = profile_span(points.len(), |i| {
        points[i].x != low.x || !points[i].y.is_finite()
    });
    points.truncate(span.end);
    points.drain(..span.start);
    // Supplied widths need not vanish at the ends of the support.
    let first = points[0];
    let last = points[points.len() - 1];
    if last.x != high.x {
        points.push(high);
    }
    if first.x != low.x {
        points.push(low);
    }
}

#[cfg(test)]
#[test]
fn density_outlines_close_at_the_first_coincident_node_of_each_tail() {
    let x = [0., 0., 1., 0., 2., 0., 0., 0.];
    let curve: Vec<_> = (0..)
        .zip(x)
        .map(|(y, x)| Point2D::new(x, f64::from(y)))
        .collect();
    let mut cloud = curve.clone();
    close_cloud(&mut cloud, curve[0], curve[7], true);
    assert_eq!(cloud, curve[1..=5]);

    let mut full = curve.clone();
    full.extend(curve.iter().rev().map(|p| Point2D::new(-p.x, p.y)));
    close_mirrored_profile(&mut full);
    assert_eq!(&full[..cloud.len()], &cloud);
    assert!(cloud
        .iter()
        .zip(full[cloud.len()..].iter().rev())
        .all(|(a, b)| *a == Point2D::new(-b.x, b.y)));
    assert_eq!(full.len(), 2 * cloud.len());

    let mut supplied = curve[2..=4].to_vec();
    let low = Point2D::new(0., 2.);
    let high = Point2D::new(0., 4.);
    close_cloud(&mut supplied, low, high, true);
    assert_eq!(supplied, [curve[2], curve[3], curve[4], high, low]);
}

fn group_color(
    group: &crate::plots::distribution_sample::DistributionGroup,
    colors: &crate::theme::CategoryColors,
) -> Result<(u8, u8, u8), Error> {
    colors.color(group.hue_label.as_deref().unwrap_or(&group.label))
}

fn violin_summary_with_source(values: &[f64]) -> Result<ViolinSummary, Error> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite()) {
        return Err(Error::Data(
            "violin: samples must be finite and nonempty".into(),
        ));
    }
    let mut sorted = Vec::new();
    crate::data::source::reserve_source(&mut sorted, values.len())?;
    sorted.extend_from_slice(values);
    crate::data::source::sort_numeric_source(&mut sorted)?;
    let q1 = crate::stats::distribution::sorted_quantile(&sorted, 0.25);
    let median = crate::stats::distribution::sorted_quantile(&sorted, 0.5);
    let q3 = crate::stats::distribution::sorted_quantile(&sorted, 0.75);

    let (lo_fence, hi_fence) = crate::stats::distribution::tukey_fences(q1, q3)?;
    let lo_whisker = values
        .iter()
        .copied()
        .filter(|value| *value >= lo_fence)
        .fold(f64::INFINITY, f64::min)
        .min(q1);
    let hi_whisker = values
        .iter()
        .copied()
        .filter(|value| *value <= hi_fence)
        .fold(f64::NEG_INFINITY, f64::max)
        .max(q3);
    Ok(ViolinSummary {
        q1,
        median,
        q3,
        lo_whisker,
        hi_whisker,
        lo_fence,
        hi_fence,
    })
}
