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

pub(crate) mod curves;
pub(crate) mod geometry;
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

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ViolinSummary {
    pub(crate) q1: f64,
    pub(crate) median: f64,
    pub(crate) q3: f64,
    pub(crate) lo_whisker: f64,
    pub(crate) hi_whisker: f64,
    pub(crate) lo_fence: f64,
    pub(crate) hi_fence: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct PreparedViolinProfile {
    pub(crate) category_key: crate::data::RawKey,
    pub(crate) category_label: String,
    pub(crate) series_key: Option<crate::data::RawKey>,
    pub(crate) series_label: Option<String>,
    pub(crate) hue_label: Option<String>,
    pub(crate) x_index: usize,
    pub(crate) full_series_index: usize,
    pub(crate) slot_series_index: usize,
    pub(crate) slot_series_count: usize,
    pub(crate) grid: Vec<f64>,
    pub(crate) densities: Vec<f64>,
    pub(crate) display_widths: Vec<f64>,
    pub(crate) display_maximum: f64,
    pub(crate) summary: Option<ViolinSummary>,
    pub(crate) observations:
        Option<Vec<crate::plots::distribution_sample::DistributionObservation>>,
    pub(crate) count: Option<u64>,
    pub(crate) mean: Option<f64>,
    pub(crate) extrema: Option<(f64, f64)>,
    pub(crate) quantiles: Vec<(f64, f64)>,
    pub(crate) close_ends: bool,
    pub(crate) line_alpha: Option<crate::alpha::ResolvedAlpha>,
    pub(crate) fill_alpha: Option<crate::alpha::ResolvedAlpha>,
    pub(crate) partition_row: Vec<crate::data::RawKey>,
    pub(crate) source_rows: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DistributionLayout {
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
    pub(crate) category_keys: Vec<crate::data::RawKey>,
    pub(crate) series_keys: Vec<crate::data::RawKey>,
    pub(crate) support_range: (f64, f64),
    grid: Vec<f64>,
    densities: Vec<ViolinDensity>,
    pub(crate) profiles: Vec<PreparedViolinProfile>,
    pub(crate) supplied: Option<result::DensityProfiles>,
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
        let ridgeline = chart.kind() == crate::plots::PlotKind::Ridgeline;
        let fill = if ridgeline {
            theme
                .marks
                .get_fills()
                .get_densities()
                .get_density_area()
                .backend_style((0, 0, 0))
        } else {
            theme
                .marks
                .get_fills()
                .get_bodies()
                .get_violin_body()
                .backend_style((0, 0, 0))
        };
        let has_outline = if ridgeline {
            theme
                .marks
                .get_fills()
                .get_densities()
                .get_density_area()
                .get_outline()
                .is_some_and(|outline| outline.mapped_width().is_some())
        } else {
            theme
                .marks
                .get_fills()
                .get_bodies()
                .get_violin_body()
                .get_outline()
                .is_some_and(|outline| outline.mapped_width().is_some())
        };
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
                fill.clone(),
                has_outline,
            )?;
            if ridgeline {
                continue;
            }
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

fn resolved_widths(chart: &PlotDescription, count: usize) -> (f64, f64) {
    use crate::elements::{primary_emit::resolve_body_width_override, ElementRole};
    let width = resolve_body_width_override(chart, ElementRole::ViolinBody)
        .unwrap_or_else(|| group_width(count));
    let half =
        resolve_body_width_override(chart, ElementRole::BoxBody).map_or(width * 0.08, |w| w * 0.5);
    (width, half)
}

fn group_width(count: usize) -> f64 {
    if count == 0 {
        0.8
    } else {
        (0.72 / count as f64).min(0.34)
    }
}

/// Trim both ends by the resolved ink footprint in screen order, then
/// restore the authored strip direction for jitter and supplied offsets.
fn strip_centers(
    theme: &crate::text::TextRequestContext<'_, '_>,
    ink: Option<crate::render::geometry::GeometryBox>,
    box_edge: f64,
    start: f64,
    end: f64,
    scope: &crate::layout::fit::FitScope,
    index: usize,
) -> Result<(f64, f64), crate::layout::fit::PlanError> {
    let reversed = start > end;
    let left = ink.map_or(0., |p| (-p.left).max(0.));
    let right = ink.map_or(0., |p| p.right.max(0.));
    let outline = crate::render::geometry::rectangular_fill_ink_bounds(
        &theme
            .marks
            .get_fills()
            .get_bodies()
            .get_inner_summary()
            .backend_style(),
    )?
    .map_or(0., |b| {
        if reversed {
            (-b.left).max(0.)
        } else {
            b.right.max(0.)
        }
    });
    let clearance = if reversed {
        box_edge - start
    } else {
        start - box_edge
    };
    let lo = start.min(end) + left;
    let hi = start.max(end) - right;
    if clearance <= outline || hi < lo {
        return Err(scope.child(crate::layout::AddressRole::CategoricalSeriesSlot,index)?.failure(
            crate::layout::fit::FitKind::SpecializedGeometry,
            "raincloud: panel is too narrow to separate the complete observation strip from the IQR box; increase width or reduce series"
        ).into());
    }
    Ok(if reversed { (hi, lo) } else { (lo, hi) })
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
    let raincloud = chart.kind() == crate::plots::PlotKind::Raincloud;
    let horizontal = chart.kind() == crate::plots::PlotKind::Ridgeline
        || (!raincloud
            && chart.violin_orientation() == crate::coordinates::Orientation::Horizontal);
    let cat_axis = usize::from(horizontal);
    let val_axis = 1 - cat_axis;
    let x_levels = &registered
        .expect("prepared sampled distribution occurrence")
        .axes
        .groups(cat_axis)
        .expect("prepared distribution categories")
        .raw;
    if x_levels.is_empty()
        || (!raincloud && prepared.profiles.is_empty())
        || (raincloud
            && (sample.groups.is_empty() || sample.groups.len() != prepared.densities.len()))
    {
        return Err(Error::Render(
            "sampled distribution groups and prepared KDEs differ".into(),
        ));
    }
    let group_levels = &sample.group_levels;
    let grouped = !group_levels.is_empty();
    let width = group_width(group_levels.len());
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
    let val_span = if registered.expect("prepared occurrence").raw_windows()[val_axis].is_none() {
        numeric
    } else {
        0.0
    };
    Ok(if horizontal {
        (val_span, categorical)
    } else {
        (categorical, val_span)
    })
}

pub(crate) fn prepare(
    chart: &crate::builder::PlotDescription,
    data: PlotData<'_, '_>,
    facet: Option<crate::data::FacetAxisSources<'_>>,
) -> Result<(PreparedViolin, Vec<String>, Vec<String>), Error> {
    let is_violin = chart.kind() == crate::plots::PlotKind::Violin;
    let is_ridgeline = chart.kind() == crate::plots::PlotKind::Ridgeline;
    let is_profile_family = is_violin || is_ridgeline;
    let family = chart.kind().name();
    if is_violin {
        geometry::resolve_placement(chart)?;
    }
    let val_axis = usize::from(
        !(is_ridgeline
            || (is_violin
                && chart.violin_orientation() == crate::coordinates::Orientation::Horizontal)),
    );
    let measure = super::distribution_units::Measure::new(chart, val_axis)?;
    let (mut sample, categories, mut hue_levels) =
        crate::plots::distribution_sample::prepare_scoped(chart, data, family, facet)?;
    if is_profile_family {
        if let Some(order) = chart.profile_series_order() {
            if is_violin {
                geometry::validate_series_declarations(chart, &sample.group_levels)?;
            }
            let order_index: std::collections::HashMap<&str, usize> = order
                .iter()
                .enumerate()
                .map(|(i, s)| (s.as_str(), i))
                .collect();
            sample.group_levels = order.to_vec();
            hue_levels = order.to_vec();
            for group in &mut sample.groups {
                if let Some(label) = &group.group_label {
                    group.group_index = *order_index.get(label.as_str()).ok_or_else(|| {
                        Error::Data(
                            format!(
                                "{family} series_order is missing observed series level {label:?}"
                            )
                            .into(),
                        )
                    })?;
                }
            }
        } else if is_violin {
            geometry::validate_series_declarations(chart, &sample.group_levels)?;
        }
    }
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

    let fit = super::kde::WidthFit::axis(chart, val_axis);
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
    let grid_groups = extent_groups
        .iter()
        .zip(&widths)
        .map(|(values, &bandwidth)| (values.as_slice(), bandwidth));
    let mut grid = super::kde::grid::resolved_grid(
        grid_groups,
        support_range.0,
        support_range.1,
        chart.density_kernel_spec(),
        64,
    )
    .map_err(|error| error.with_prefix(family))?;
    let kernels = crate::data::source::collect_source(sample.groups.iter().map(|group| {
        crate::stats::distribution::Evaluator::prepare(chart.density_kernel_spec())
            .map_err(|e| e.with_prefix(&format!("{family}: group {:?}", group.label)))
    }))?;

    let pop_keys = is_profile_family.then(|| curves::violin_population_keys(chart));
    let mut partition_rows: Vec<Vec<crate::data::RawKey>> = Vec::with_capacity(sample.groups.len());
    let mut group_grids: Vec<Vec<f64>> = Vec::with_capacity(sample.groups.len());
    if let Some(pop_keys) = &pop_keys {
        let grid_scope = chart.profile_grid_scope();
        let grid_part = crate::stats::Partition::new(pop_keys, grid_scope)?;
        let _ = pop_keys.resolve(chart.profile_scope())?;
        for group in &sample.groups {
            let slot = group
                .observations
                .first()
                .map(|o| o.alpha.slot)
                .ok_or_else(|| Error::Data(format!("{family}: empty observation group").into()))?;
            partition_rows.push(pop_keys.row(slot)?);
        }
        if chart.has_facets()
            && matches!(
                grid_scope,
                crate::stats::DistributionScope::Plot | crate::stats::DistributionScope::By(_)
            )
        {
            let shared_grids = curves::prepare_shared_violin_grids(chart, val_axis)?;
            for row in &partition_rows {
                let key = grid_part.key(row);
                let g = shared_grids.get(&key).ok_or_else(|| {
                    Error::Render("violin: missing precomputed shared grid partition".into())
                })?;
                group_grids.push(g.clone());
            }
        } else if *grid_scope == crate::stats::DistributionScope::Panel {
            for _ in 0..sample.groups.len() {
                group_grids.push(grid.clone());
            }
        } else {
            let mut bucket_indices: std::collections::HashMap<
                Vec<crate::data::RawKey>,
                Vec<usize>,
            > = std::collections::HashMap::new();
            for (index, row) in partition_rows.iter().enumerate() {
                bucket_indices
                    .entry(grid_part.key(row))
                    .or_default()
                    .push(index);
            }
            let mut bucket_grids: std::collections::HashMap<Vec<crate::data::RawKey>, Vec<f64>> =
                std::collections::HashMap::with_capacity(bucket_indices.len());
            for (key, indices) in bucket_indices {
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                for &idx in &indices {
                    for &v in &extent_groups[idx] {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                let g_range = kde_support_range(
                    indices
                        .iter()
                        .map(|&idx| (extent_groups[idx].as_slice(), widths[idx])),
                    2.0,
                )?
                .ok_or_else(|| Error::Data(format!("{family}: no finite KDE support").into()))?;
                let g_range = (g_range.0.min(lo.next_down()), g_range.1.max(hi.next_up()));
                let b_grid = super::kde::grid::resolved_grid(
                    indices
                        .iter()
                        .map(|&idx| (extent_groups[idx].as_slice(), widths[idx])),
                    g_range.0,
                    g_range.1,
                    chart.density_kernel_spec(),
                    64,
                )
                .map_err(|error| error.with_prefix(family))?;
                bucket_grids.insert(key, b_grid);
            }
            for row in &partition_rows {
                let key = grid_part.key(row);
                group_grids.push(bucket_grids[&key].clone());
            }
        }
    } else {
        for _ in 0..sample.groups.len() {
            partition_rows.push(Vec::new());
            group_grids.push(grid.clone());
        }
    }

    let mut densities =
        crate::data::source::collect_source(extent_groups.iter().zip(&widths).enumerate().map(
            |(index, (values, &bandwidth))| {
                let summary = violin_summary_with_source(values)?;
                let eval_grid = &group_grids[index];
                let densities = evaluate_fitted(&kernels[index], values, eval_grid, bandwidth)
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
    if densities.iter().any(|density| density.maximum <= 0.0) {
        return Err(Error::Data(
            "categorical density cannot represent a positive interior width".into(),
        ));
    }
    if let Some(units) = measure.as_deref() {
        for (i, density) in densities.iter_mut().enumerate() {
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
            units.densities(&group_grids[i], &mut density.densities)?;
            density.maximum = interior_peak(&density.densities);
            density.bandwidth = units.bandwidth.convert(density.bandwidth)?;
            units.grid(&mut group_grids[i])?;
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

    // Build unified PreparedViolinProfile entries for Violin rendering and normalization.
    let mut slot_members: std::collections::HashMap<usize, Vec<usize>> =
        std::collections::HashMap::new();
    for group in &sample.groups {
        slot_members
            .entry(group.x_index)
            .or_default()
            .push(group.group_index);
    }
    let mut slot_member_pos: std::collections::HashMap<(usize, usize), usize> =
        std::collections::HashMap::new();
    for (&x_idx, members) in &mut slot_members {
        members.sort_unstable();
        members.dedup();
        for (pos, &ser_idx) in members.iter().enumerate() {
            slot_member_pos.insert((x_idx, ser_idx), pos);
        }
    }
    let cat_axis_values = chart.input_ref().positions().map(|(pos, _)| pos.values());
    let series_values = chart.series_values();
    let mut category_keys: Vec<crate::data::RawKey> = categories
        .iter()
        .map(|label| crate::data::RawKey::from(label.as_str()))
        .collect();
    let mut series_keys: Vec<crate::data::RawKey> = sample
        .group_levels
        .iter()
        .map(|label| crate::data::RawKey::from(label.as_str()))
        .collect();
    let requested_quantiles: &[f64] = if is_ridgeline {
        &[]
    } else {
        &chart.violin_spec().quantiles
    };
    let mut profiles = Vec::with_capacity(sample.groups.len());
    let mut overall_lo = grid[0];
    let mut overall_hi = grid[grid.len() - 1];
    for (i, group) in sample.groups.iter().enumerate() {
        let density = &densities[i];
        let p_grid = &group_grids[i];
        overall_lo = overall_lo.min(p_grid[0]);
        overall_hi = overall_hi.max(p_grid[p_grid.len() - 1]);
        let present = &slot_members[&group.x_index];
        let slot_series_index = *slot_member_pos
            .get(&(group.x_index, group.group_index))
            .ok_or_else(|| Error::Render("violin: group missing from slot membership".into()))?;
        let slot_series_count = if sample.group_levels.is_empty() {
            0
        } else {
            present.len()
        };
        let rep_slot = group.observations.first().map(|o| o.alpha.slot);
        let category_key = rep_slot
            .and_then(|slot| cat_axis_values.and_then(|vals| vals.position_key(slot)))
            .unwrap_or_else(|| crate::data::RawKey::from(group.label.as_str()));
        if group.x_index < category_keys.len() {
            category_keys[group.x_index] = category_key.clone();
        }
        let series_key = group.group_label.as_ref().map(|label| {
            rep_slot
                .and_then(|slot| series_values.and_then(|vals| vals.key_at(slot)))
                .unwrap_or_else(|| crate::data::RawKey::from(label.as_str()))
        });
        if let Some(sk) = &series_key {
            if group.group_index < series_keys.len() {
                series_keys[group.group_index] = sk.clone();
            }
        }
        let mut sorted: Vec<f64> = group.observations.iter().map(|o| o.value).collect();
        crate::data::source::sort_numeric_source(&mut sorted)?;
        let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
        let extrema = (sorted[0], sorted[sorted.len() - 1]);
        let quantiles: Vec<(f64, f64)> = requested_quantiles
            .iter()
            .map(|&p| (p, crate::stats::distribution::sorted_quantile(&sorted, p)))
            .collect();
        let display_widths: Vec<f64> = density
            .display_values()
            .map(|v| v / density.maximum)
            .collect();
        profiles.push(PreparedViolinProfile {
            category_key,
            category_label: group.label.clone(),
            series_key,
            series_label: group.group_label.clone(),
            hue_label: group.hue_label.clone(),
            x_index: group.x_index,
            full_series_index: group.group_index,
            slot_series_index,
            slot_series_count,
            grid: p_grid.clone(),
            densities: density.densities.clone(),
            display_widths,
            display_maximum: density.maximum,
            summary: Some(density.summary.clone()),
            observations: Some(group.observations.clone()),
            count: Some(group.observations.len() as u64),
            mean: Some(mean),
            extrema: Some(extrema),
            quantiles,
            close_ends: true,
            line_alpha: group.line_alpha,
            fill_alpha: group.fill_alpha,
            partition_row: partition_rows[i].clone(),
            source_rows: Vec::new(),
        });
    }
    if let Some(pop_keys) = &pop_keys {
        curves::apply_panel_normalization(chart, pop_keys, &mut profiles)?;
    }

    Ok((
        PreparedViolin {
            sample,
            category_keys,
            series_keys,
            support_range: (overall_lo, overall_hi),
            measure,
            grid,
            densities,
            profiles,
            supplied: None,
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
    if chart.kind() == crate::plots::PlotKind::Ridgeline {
        return crate::plots::ridgeline::measure_marks(
            chart, prepared, retained, context, request, layout,
        );
    }
    if chart.kind() == crate::plots::PlotKind::Violin {
        return measure_violin_marks(chart, prepared, retained, context, request, layout);
    }
    let distribution_layout = DistributionLayout::Raincloud;
    let theme = request;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let sample = &prepared.sample;
    let x_levels = &context
        .registered
        .axes
        .groups(0)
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
            crate::significance::GroupAnchors::Uniform(0.72),
            base_display_range,
            &layout.projection,
            false,
            theme,
            context.fit_scope(),
        )?
    };

    let proj = &layout.projection;

    let (violin_w_data, box_half_width) = resolved_widths(chart, group_levels.len());
    let n_grid = prepared.grid.len();
    let (support_low, support_high) = support_range;

    let mut payload = DistributionPayload::new(layout.projection.panel_box());
    for (i, group) in sample.groups.iter().enumerate() {
        let density = &prepared.densities[i];
        let summary = &density.summary;
        let grid = &prepared.grid;
        let max_d = density.maximum;

        let proj = proj.for_mark_slot(group.x_index);
        let center_x_data = crate::plots::distribution_sample::center(group, group_levels.len());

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
        for (index, group) in sample.groups.iter().enumerate() {
            let proj = proj.for_mark_slot(group.x_index);
            let center = crate::plots::distribution_sample::center(group, group_levels.len());
            let (box_right, _) = proj.project(center + violin_w_data * 0.02 + box_half_width, 0.0);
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
            let (strip_min, strip_max) = strip_centers(
                theme,
                point_ink,
                box_right,
                strip_left,
                strip_right,
                context.fit_scope(),
                index,
            )?;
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
        for group in &sample.groups {
            let proj = proj.for_mark_slot(group.x_index);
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

fn project_pair(proj: &crate::layout::Projection, horizontal: bool, pos: f64, val: f64) -> Point2D {
    let (x, y) = if horizontal {
        proj.project(val, pos)
    } else {
        proj.project(pos, val)
    };
    Point2D::new(x, y)
}

fn try_project_pair(
    proj: &crate::layout::Projection,
    horizontal: bool,
    pos: f64,
    val: f64,
) -> Result<Point2D, Error> {
    let (x, y) = if horizontal {
        proj.try_project(val, pos)?
    } else {
        proj.try_project(pos, val)?
    };
    Ok(Point2D::new(x, y))
}

#[allow(
    clippy::float_cmp,
    reason = "exact projected coordinates define coincident edges"
)]
fn close_half_profile(
    points: &mut Vec<Point2D>,
    low: Point2D,
    high: Point2D,
    horizontal: bool,
    cartesian: bool,
) {
    if !cartesian {
        points.extend([high, low]);
        return;
    }
    if !horizontal {
        close_cloud(points, low, high, true);
        return;
    }
    if low.y != high.y {
        points.extend([high, low]);
        return;
    }
    let span = profile_span(points.len(), |i| {
        points[i].y != low.y || !points[i].x.is_finite()
    });
    points.truncate(span.end);
    points.drain(..span.start);
    let first = points[0];
    let last = points[points.len() - 1];
    if last.y != high.y {
        points.push(high);
    }
    if first.y != low.y {
        points.push(low);
    }
}

fn measure_violin_marks(
    chart: &PlotDescription,
    prepared: &PreparedViolin,
    retained: &PreparedDistribution,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    use crate::elements::{primary_emit::resolve_body_width_override, ElementRole, ElementSide};
    use crate::plots::ViolinInner;
    use geometry::{compute_slot_geometry, interpolate_width, resolve_placement, ResolvedSideMode};

    let theme = request;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let spec = chart.violin_spec();
    let horizontal = spec.orientation == crate::coordinates::Orientation::Horizontal;
    let cat_axis = usize::from(horizontal);
    let val_side = if horizontal {
        crate::layout::AxisSide::Bottom
    } else {
        crate::layout::AxisSide::Left
    };
    let val_coord = |pt: Point2D| if horizontal { pt.x } else { pt.y };

    let x_levels = &context
        .registered
        .axes
        .groups(cat_axis)
        .expect("prepared distribution categories")
        .raw;
    let group_levels = &prepared.sample.group_levels;
    let base_display_range = if horizontal {
        layout.projection.x_range()
    } else {
        layout.projection.y_range()
    };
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

    let placement = resolve_placement(chart)?;
    let body_width_override = resolve_body_width_override(chart, ElementRole::ViolinBody);
    let box_width_override = resolve_body_width_override(chart, ElementRole::BoxBody);

    let significance = if context
        .registered
        .significance_annotations()
        .next()
        .is_none()
    {
        None
    } else {
        let cols = group_levels.len().max(1);
        let mut rendered_maxima =
            crate::data::source::collect_source((0..x_levels.len()).map(|_| {
                crate::data::source::collect_source((0..cols).map(|_| Ok(f64::NEG_INFINITY)))
            }))?;
        let mut explicit_positions =
            crate::data::source::collect_source((0..x_levels.len()).map(|i| {
                let c = i as f64 + 0.5;
                crate::data::source::collect_source((0..cols).map(|_| Ok(c)))
            }))?;
        for profile in &prepared.profiles {
            let slot = compute_slot_geometry(
                chart,
                placement,
                profile.x_index,
                profile.series_label.as_deref(),
                profile.full_series_index,
                group_levels.len(),
                profile.slot_series_index,
                profile.slot_series_count,
                body_width_override,
            );
            let outer = profile_outer_extent(profile, spec, overlay);
            let col = if group_levels.is_empty() {
                0
            } else {
                profile.full_series_index
            };
            if profile.x_index < rendered_maxima.len()
                && col < rendered_maxima[profile.x_index].len()
            {
                rendered_maxima[profile.x_index][col] =
                    rendered_maxima[profile.x_index][col].max(outer);
                explicit_positions[profile.x_index][col] = slot.center;
            }
        }
        let ambiguous_reason = (!group_levels.is_empty()
            && placement == geometry::ViolinPlacement::Identity)
            .then_some("series-qualified significance targets are ambiguous for identity-positioned violins");
        Some(crate::significance::plan_grouped_at(
            context.registered,
            context.registered.significance_annotations(),
            x_levels,
            group_levels,
            &rendered_maxima,
            &explicit_positions,
            base_display_range,
            &layout.projection,
            horizontal,
            ambiguous_reason,
            theme,
            context.fit_scope(),
        )?)
    };

    let proj = &layout.projection;
    let sources = crate::input::samples::SampleSources::for_picking(context)?;
    let mut payload = DistributionPayload::new(layout.projection.panel_box());

    for profile in &prepared.profiles {
        if prepared.supplied.is_none() {
            if let Some(obs) = &profile.observations {
                payload.aggregate(chart, sources.as_ref(), obs)?;
            }
        }
        let proj = proj.for_mark_slot(profile.x_index);
        let slot = compute_slot_geometry(
            chart,
            placement,
            profile.x_index,
            profile.series_label.as_deref(),
            profile.full_series_index,
            group_levels.len(),
            profile.slot_series_index,
            profile.slot_series_count,
            body_width_override,
        );
        let box_half_width = box_width_override.map_or(slot.width * 0.08, |w| w * 0.5);
        let color_raw_key = profile.series_key.as_ref().unwrap_or(&profile.category_key);
        let color = if colors.index_of_key(color_raw_key).is_some() {
            colors.color_key(color_raw_key)?
        } else {
            let color_key = profile
                .hue_label
                .as_deref()
                .unwrap_or(&profile.category_label);
            colors.color(color_key)?
        };
        let fill = crate::alpha::marks::fill_style(
            profile.fill_alpha,
            theme
                .marks
                .get_fills()
                .get_bodies()
                .get_violin_body()
                .backend_style(color),
        );
        let gk = if prepared.supplied.is_some()
            || !matches!(color_raw_key, crate::data::RawKey::String(_))
        {
            Some(crate::data::GroupKey::single(color_raw_key.clone()))
        } else {
            chart.resolve_mark_group_key(
                profile.hue_label.as_deref(),
                None,
                Some(&profile.category_label),
            )
        };
        let p_lo = profile.grid[0];
        let p_hi = profile.grid[profile.grid.len() - 1];

        // 1. Violin body polygon (Both or Half)
        match slot.mode {
            ResolvedSideMode::Both => {
                let n = profile.grid.len();
                let mut pts = Vec::new();
                crate::data::source::reserve_source(&mut pts, 2 * n + 1)?;
                for (&gy, &q) in profile.grid.iter().zip(&profile.display_widths) {
                    let (_, hi) = slot.bounds_at(q);
                    pts.push(project_pair(&proj, horizontal, hi, gy));
                }
                proj.validate_span(
                    val_side,
                    (p_lo, p_hi),
                    (val_coord(pts[0]), val_coord(pts[pts.len() - 1])),
                    p_lo < p_hi,
                    "violin polygon support",
                )?;
                for (&gy, &q) in profile.grid.iter().zip(&profile.display_widths).rev() {
                    let (lo, _) = slot.bounds_at(q);
                    pts.push(project_pair(&proj, horizontal, lo, gy));
                }
                if profile.close_ends && !proj.has_custom_coordinates() {
                    close_mirrored_profile(&mut pts);
                }
                payload.polygon_tagged(
                    pts,
                    fill,
                    crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::ViolinBody)
                        .with_group(gk.clone()),
                )?;
            }
            ResolvedSideMode::Half { spine, dir, .. } => {
                let n = profile.grid.len();
                let mut pts = Vec::new();
                crate::data::source::reserve_source(&mut pts, n + 2)?;
                for (&gy, &q) in profile.grid.iter().zip(&profile.display_widths) {
                    let (lo, hi) = slot.bounds_at(q);
                    let pos = if dir < 0.0 { lo } else { hi };
                    pts.push(project_pair(&proj, horizontal, pos, gy));
                }
                let spine_low = project_pair(&proj, horizontal, spine, p_lo);
                let spine_high = project_pair(&proj, horizontal, spine, p_hi);
                proj.validate_span(
                    val_side,
                    (p_lo, p_hi),
                    (val_coord(spine_low), val_coord(spine_high)),
                    p_lo < p_hi,
                    "violin polygon support",
                )?;
                if profile.close_ends {
                    close_half_profile(
                        &mut pts,
                        spine_low,
                        spine_high,
                        horizontal,
                        !proj.has_custom_coordinates(),
                    );
                } else {
                    pts.push(spine_high);
                    pts.push(spine_low);
                }
                payload.polygon_tagged(
                    pts,
                    fill,
                    crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::ViolinBody)
                        .with_group(gk.clone()),
                )?;
            }
        }

        let summary_line = crate::alpha::marks::line_style(
            profile.line_alpha,
            theme
                .marks
                .get_strokes()
                .get_summaries()
                .get_summary()
                .backend_style(),
        );
        let median_line = crate::alpha::marks::line_style(
            profile.line_alpha,
            theme
                .marks
                .get_strokes()
                .get_summaries()
                .get_median()
                .backend_style(),
        );

        // 2. Inner representation
        let effective_inner = match spec.inner {
            ViolinInner::Auto => {
                if profile.summary.is_some() {
                    ViolinInner::Box
                } else {
                    ViolinInner::None
                }
            }
            other => other,
        };
        let mut drew_median = false;

        match effective_inner {
            ViolinInner::Box => {
                if let Some(summary) = &profile.summary {
                    let (box_lo, box_hi, wc) = slot.box_bounds(box_half_width);
                    let w_lo = try_project_pair(&proj, horizontal, wc, summary.lo_whisker)?;
                    let w_hi = try_project_pair(&proj, horizontal, wc, summary.hi_whisker)?;
                    let b_q1_lo = project_pair(&proj, horizontal, box_lo, summary.q1);
                    let b_q1_hi = project_pair(&proj, horizontal, box_hi, summary.q1);
                    let b_q3_hi = project_pair(&proj, horizontal, box_hi, summary.q3);
                    let b_q3_lo = project_pair(&proj, horizontal, box_lo, summary.q3);
                    let cap_lo_a = project_pair(&proj, horizontal, box_lo, summary.lo_whisker);
                    let cap_lo_b = project_pair(&proj, horizontal, box_hi, summary.lo_whisker);
                    let cap_hi_a = project_pair(&proj, horizontal, box_lo, summary.hi_whisker);
                    let cap_hi_b = project_pair(&proj, horizontal, box_hi, summary.hi_whisker);
                    let med_a = project_pair(&proj, horizontal, box_lo, summary.median);
                    let med_b = project_pair(&proj, horizontal, box_hi, summary.median);

                    for (source, projected, ctx_label) in [
                        (
                            (summary.q1, summary.q3),
                            (val_coord(b_q1_lo), val_coord(b_q3_lo)),
                            "violin box polygon",
                        ),
                        (
                            (summary.lo_whisker, summary.hi_whisker),
                            (val_coord(w_lo), val_coord(w_hi)),
                            "violin whisker",
                        ),
                    ] {
                        proj.validate_span(
                            val_side,
                            source,
                            projected,
                            source.0 < source.1,
                            ctx_label,
                        )?;
                    }
                    payload.line_tagged(
                        &[w_lo, w_hi],
                        &summary_line,
                        crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::Whisker)
                            .with_group(gk.clone()),
                    )?;
                    payload.line_tagged(
                        &[cap_lo_a, cap_lo_b],
                        &summary_line,
                        crate::elements::primary_emit::PrimaryMarkTag::role(
                            ElementRole::WhiskerCap,
                        )
                        .with_side(ElementSide::Lower)
                        .with_group(gk.clone()),
                    )?;
                    payload.line_tagged(
                        &[cap_hi_a, cap_hi_b],
                        &summary_line,
                        crate::elements::primary_emit::PrimaryMarkTag::role(
                            ElementRole::WhiskerCap,
                        )
                        .with_side(ElementSide::Upper)
                        .with_group(gk.clone()),
                    )?;
                    let box_fill = theme
                        .marks
                        .get_fills()
                        .get_bodies()
                        .get_inner_summary()
                        .backend_style();
                    payload.polygon_tagged(
                        vec![b_q1_lo, b_q1_hi, b_q3_hi, b_q3_lo],
                        box_fill,
                        crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::BoxBody)
                            .with_group(gk.clone()),
                    )?;
                    payload.line_tagged(
                        &[med_a, med_b],
                        &median_line,
                        crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::Median)
                            .with_group(gk.clone()),
                    )?;
                    drew_median = true;
                }
            }
            ViolinInner::Quartiles => {
                if let Some(summary) = &profile.summary {
                    for (val, is_median) in [
                        (summary.q1, false),
                        (summary.median, true),
                        (summary.q3, false),
                    ] {
                        let q = interpolate_width(&profile.grid, &profile.display_widths, val);
                        let (lo, hi) = slot.bounds_at(q);
                        let p0 = project_pair(&proj, horizontal, lo, val);
                        let p1 = project_pair(&proj, horizontal, hi, val);
                        let (style, role) = if is_median {
                            (&median_line, ElementRole::Median)
                        } else {
                            (&summary_line, ElementRole::Whisker)
                        };
                        payload.line_tagged(
                            &[p0, p1],
                            style,
                            crate::elements::primary_emit::PrimaryMarkTag::role(role)
                                .with_group(gk.clone()),
                        )?;
                    }
                    drew_median = true;
                }
            }
            ViolinInner::Points => {
                if let Some(obs_list) = &profile.observations {
                    let pos = slot.inner_point_pos();
                    let pts: Vec<Point2D> = obs_list
                        .iter()
                        .map(|o| project_pair(&proj, horizontal, pos, o.value))
                        .collect();
                    let per_pt = crate::elements::ops::has_primary_child_overrides(
                        chart,
                        ElementRole::RawPoint,
                        None,
                    ) || context.operation.pick_collector.is_some();
                    payload.scatter_tagged(
                        pts,
                        &chart.distribution_point_style(
                            theme,
                            theme.marks.get_points().get_raw_overlay(),
                            color,
                        ),
                        obs_list.iter().map(|o| o.alpha),
                        crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::RawPoint)
                            .with_group(gk.clone()),
                        chart.source_row_map(),
                        per_pt,
                    )?;
                }
            }
            ViolinInner::Stick => {
                if let Some(obs_list) = &profile.observations {
                    for obs in obs_list {
                        let q =
                            interpolate_width(&profile.grid, &profile.display_widths, obs.value);
                        let (lo, hi) = slot.bounds_at(q);
                        let p0 = project_pair(&proj, horizontal, lo, obs.value);
                        let p1 = project_pair(&proj, horizontal, hi, obs.value);
                        payload.line_tagged(
                            &[p0, p1],
                            &summary_line,
                            crate::elements::primary_emit::PrimaryMarkTag::role(
                                ElementRole::Whisker,
                            )
                            .with_row(
                                obs.alpha.slot,
                                chart
                                    .source_row_map()
                                    .and_then(|rows| rows.get(obs.alpha.slot)),
                            )
                            .with_group(gk.clone()),
                        )?;
                    }
                }
            }
            ViolinInner::Auto | ViolinInner::None => {}
        }

        // 3. Independent summary cues (means, extrema, medians, arbitrary quantiles)
        if spec.show_medians && !drew_median {
            if let Some(summary) = &profile.summary {
                let q = interpolate_width(&profile.grid, &profile.display_widths, summary.median);
                let (lo, hi) = slot.bounds_at(q);
                let p0 = project_pair(&proj, horizontal, lo, summary.median);
                let p1 = project_pair(&proj, horizontal, hi, summary.median);
                payload.line_tagged(
                    &[p0, p1],
                    &median_line,
                    crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::Median)
                        .with_group(gk.clone()),
                )?;
            }
        }
        if spec.show_extrema {
            if let Some((lo_v, hi_v)) = profile.extrema {
                let (box_lo, box_hi, wc) = slot.box_bounds(box_half_width);
                let p_lo = project_pair(&proj, horizontal, wc, lo_v);
                let p_hi = project_pair(&proj, horizontal, wc, hi_v);
                payload.line_tagged(
                    &[p_lo, p_hi],
                    &summary_line,
                    crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::Whisker)
                        .with_group(gk.clone()),
                )?;
                payload.line_tagged(
                    &[
                        project_pair(&proj, horizontal, box_lo, lo_v),
                        project_pair(&proj, horizontal, box_hi, lo_v),
                    ],
                    &summary_line,
                    crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::WhiskerCap)
                        .with_side(ElementSide::Lower)
                        .with_group(gk.clone()),
                )?;
                payload.line_tagged(
                    &[
                        project_pair(&proj, horizontal, box_lo, hi_v),
                        project_pair(&proj, horizontal, box_hi, hi_v),
                    ],
                    &summary_line,
                    crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::WhiskerCap)
                        .with_side(ElementSide::Upper)
                        .with_group(gk.clone()),
                )?;
            }
        }
        if spec.show_means {
            if let Some(mean_v) = profile.mean {
                let pos = slot.inner_point_pos();
                let pt = project_pair(&proj, horizontal, pos, mean_v);
                let mean_alpha = crate::alpha::marks::ObservationAlpha {
                    slot: 0,
                    source_row: 0,
                    value: profile.line_alpha,
                };
                payload.scatter_tagged(
                    vec![pt],
                    &chart.distribution_point_style(
                        theme,
                        theme.marks.get_points().get_raw_overlay(),
                        color,
                    ),
                    std::iter::once(mean_alpha),
                    crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::Endpoint)
                        .with_group(gk.clone()),
                    None,
                    false,
                )?;
            }
        }
        for &(_prob, val) in &profile.quantiles {
            let q = interpolate_width(&profile.grid, &profile.display_widths, val);
            let (lo, hi) = slot.bounds_at(q);
            let p0 = project_pair(&proj, horizontal, lo, val);
            let p1 = project_pair(&proj, horizontal, hi, val);
            payload.line_tagged(
                &[p0, p1],
                &summary_line,
                crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::Whisker)
                    .with_group(gk.clone()),
            )?;
        }

        // 4. Independent legacy raw_overlay
        if overlay.is_visible() {
            if let Some(obs_list) = &profile.observations {
                let pts: Vec<Point2D> = obs_list
                    .iter()
                    .map(|obs| {
                        let x = crate::plots::distribution_sample::overlay_x(
                            overlay,
                            slot.center,
                            slot.width,
                            obs.alpha.source_row,
                        );
                        project_pair(&proj, horizontal, x, obs.value)
                    })
                    .collect();
                let per_pt = crate::elements::ops::has_primary_child_overrides(
                    chart,
                    ElementRole::RawPoint,
                    None,
                ) || context.operation.pick_collector.is_some();
                payload.scatter_tagged(
                    pts,
                    &chart.distribution_point_style(
                        theme,
                        theme.marks.get_points().get_raw_overlay(),
                        color,
                    ),
                    obs_list.iter().map(|o| o.alpha),
                    crate::elements::primary_emit::PrimaryMarkTag::role(ElementRole::RawPoint)
                        .with_group(gk),
                    chart.source_row_map(),
                    per_pt,
                )?;
            }
        }
    }

    let mut result = payload.retain(layout, context)?;
    result.significance = significance;
    Ok(result)
}

fn profile_outer_extent(
    profile: &PreparedViolinProfile,
    spec: &crate::spec::ViolinSpec,
    overlay: crate::spec::RawOverlay,
) -> f64 {
    let mut hi = profile.grid.last().copied().unwrap_or(f64::NEG_INFINITY);
    if !matches!(spec.inner, crate::plots::ViolinInner::None) {
        if let Some(summary) = &profile.summary {
            hi = hi
                .max(summary.hi_whisker)
                .max(summary.q3)
                .max(summary.median);
        }
    }
    if spec.show_extrema {
        if let Some((_, ext_hi)) = profile.extrema {
            hi = hi.max(ext_hi);
        }
    }
    if spec.show_means {
        if let Some(mean) = profile.mean {
            hi = hi.max(mean);
        }
    }
    if matches!(
        spec.inner,
        crate::plots::ViolinInner::Points | crate::plots::ViolinInner::Stick
    ) || overlay.is_visible()
    {
        if let Some(obs_list) = &profile.observations {
            for obs in obs_list {
                hi = hi.max(obs.value);
            }
        }
    }
    for &(_, qv) in &profile.quantiles {
        hi = hi.max(qv);
    }
    hi
}
