//! `lichtung-plot::plots::ridgeline` — stacked density profiles along vertical
//! category baselines.
//!
//! Shares all sample KDE preparation, supplied `DensityProfiles` handling,
//! `grid_scope`/`profile_scope` partitioning, exact integral normalization,
//! and unit conversion with `plots::violin`. Owns ridgeline-specific baseline
//! overlap geometry, visible x-segment clipping across breaks/windows,
//! painter's order, and `ElementRole::DensityFill` emission.

use std::cmp::Reverse;
use std::sync::Arc;

use crate::builder::PlotDescription;
use crate::coordinates::FloatingAxis;
use crate::data::{GroupKey, SourceRows};
use crate::elements::{primary_emit::PrimaryMarkTag, ElementRole};
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::Layout;
use crate::plots::categorical_distribution::{DistributionPayload, PreparedDistribution};
use crate::plots::violin::{geometry::interpolate_width, PreparedViolin};
use crate::render::backend::Point2D;
use crate::spec::{PlotMeasureContext, RidgelineSpec};

/// Compute the vertical slot range `(0.0, top)` for `category_count` baselines
/// so that the top-most ridge (`baseline = n - 0.5`, `peak = baseline + peak_height`)
/// is never clipped by the panel boundary while preserving exact baseline spacing `1.0`
/// and `baseline_spacing / peak_height == 1.0 - overlap`.
#[must_use]
pub(crate) fn y_slot_range(category_count: usize, spec: &RidgelineSpec) -> (f64, f64) {
    if category_count == 0 {
        return (0.0, 0.0);
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "category counts are bounded admitted source levels"
    )]
    let (n, top_baseline) = (category_count as f64, (category_count - 1) as f64 + 0.5);
    // Small headroom (5% of peak height) ensures outline strokes at the top crest are not clipped.
    let top = (top_baseline + spec.peak_height() * 1.05).max(n);
    (0.0, top)
}

/// Clip a piecewise-linear `(grid, display_widths)` profile to `[seg_lo, seg_hi]`,
/// returning `(x, width)` pairs when the overlap has positive horizontal span.
fn clip_profile_segment(
    grid: &[f64],
    widths: &[f64],
    seg_lo: f64,
    seg_hi: f64,
) -> Option<Vec<(f64, f64)>> {
    let p_lo = *grid.first()?;
    let p_hi = *grid.last()?;
    let lo = seg_lo.max(p_lo);
    let hi = seg_hi.min(p_hi);
    if !lo.is_finite() || !hi.is_finite() || lo >= hi {
        return None;
    }
    let mut out = Vec::new();
    let q_lo = interpolate_width(grid, widths, lo);
    out.push((lo, q_lo));
    for (&gx, &gq) in grid.iter().zip(widths) {
        if gx > lo && gx < hi {
            out.push((gx, gq));
        }
    }
    let q_hi = interpolate_width(grid, widths, hi);
    out.push((hi, q_hi));
    Some(out)
}

fn profile_member_rows(
    chart: &PlotDescription,
    profile: &crate::plots::violin::PreparedViolinProfile,
    is_supplied: bool,
) -> crate::Result<Option<Arc<SourceRows>>> {
    if !is_supplied {
        let Some(obs) = &profile.observations else {
            return Ok(None);
        };
        if obs.is_empty() {
            return Ok(None);
        }
        let rows = SourceRows::new(obs.iter().map(|o| o.alpha.source_row))?;
        return Ok(Some(crate::data::source::source_arc(rows)?));
    }
    if profile.source_rows.is_empty() {
        return Ok(None);
    }
    let mapped = if let Some(map) = chart.source_row_map() {
        map.select(&profile.source_rows)?
    } else {
        SourceRows::new(profile.source_rows.iter().copied())?
    };
    Ok(Some(crate::data::source::source_arc(mapped)?))
}

/// Measure and project ridgeline polygons using the shared `PreparedViolin` profiles.
#[expect(
    clippy::too_many_lines,
    reason = "single pass owns painter order, provenance binding, break clipping, and polygon emission"
)]
pub(crate) fn measure_marks(
    chart: &PlotDescription,
    prepared: &PreparedViolin,
    retained: &PreparedDistribution,
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let theme = request;
    theme.text.prepared_font_environment()?;
    let data = context.data()?;
    let spec = chart.ridgeline_spec();
    let peak_height = spec.peak_height();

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

    let proj = &layout.projection;
    let sources = crate::input::samples::SampleSources::for_picking(context)?;
    let supplied_curves = if prepared.supplied.is_some() {
        crate::plots::categorical_distribution::picked_role(context, crate::data::DataRole::Curves)?
    } else {
        None
    };
    let supplied_domain = supplied_curves
        .as_ref()
        .and_then(|value| value.info().domains().first());
    let visible_x = FloatingAxis::sample_varying_segments(proj.x_range(), proj.x_breaks());
    let mut payload = DistributionPayload::new(proj.panel_box());

    // Paint from highest screen baseline (smallest y_px) down to lowest so
    // foreground ridges occlude background ridges cleanly under both categorical
    // and native_scale baselines when overlap > 0.
    let mut order: Vec<(usize, f64)> = prepared
        .profiles
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            #[expect(
                clippy::cast_precision_loss,
                reason = "category slot indices are bounded admitted levels"
            )]
            let y_base = p.x_index as f64 + 0.5;
            let y_px = proj.for_mark_slot(p.x_index).project(0.0, y_base).1;
            (idx, y_px)
        })
        .collect();
    order.sort_by(|&(ai, ay), &(bi, by)| {
        ay.total_cmp(&by).then_with(|| {
            let pa = &prepared.profiles[ai];
            let pb = &prepared.profiles[bi];
            (Reverse(pa.x_index), pa.full_series_index, ai).cmp(&(
                Reverse(pb.x_index),
                pb.full_series_index,
                bi,
            ))
        })
    });

    for (idx, _) in order {
        let profile = &prepared.profiles[idx];
        let is_supplied = prepared.supplied.is_some();
        if is_supplied {
            payload.supplied_profile_aggregate(chart, &profile.source_rows, supplied_domain)?;
        } else if let Some(obs) = &profile.observations {
            payload.aggregate(chart, sources.as_ref(), obs)?;
        }

        let proj = proj.for_mark_slot(profile.x_index);
        #[expect(
            clippy::cast_precision_loss,
            reason = "category slot indices are bounded admitted levels"
        )]
        let y_base = profile.x_index as f64 + 0.5;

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
                .get_densities()
                .get_density_area()
                .backend_style(color),
        );
        let gk = Some(match &profile.series_key {
            Some(sk) => GroupKey::tuple([profile.category_key.clone(), sk.clone()]),
            None => GroupKey::single(profile.category_key.clone()),
        });
        let member_rows = profile_member_rows(chart, profile, is_supplied)?;

        for &(seg_lo, seg_hi) in &visible_x {
            let Some(clipped) =
                clip_profile_segment(&profile.grid, &profile.display_widths, seg_lo, seg_hi)
            else {
                continue;
            };
            let s_lo = clipped[0].0;
            let s_hi = clipped[clipped.len() - 1].0;
            let mut pts = Vec::new();
            crate::data::source::reserve_source(&mut pts, clipped.len() + 2)?;
            for &(gx, q) in &clipped {
                let (px, py) = proj.project(gx, y_base + q * peak_height);
                pts.push(Point2D::new(px, py));
            }
            let (hi_x, hi_y) = proj.project(s_hi, y_base);
            let (lo_x, lo_y) = proj.project(s_lo, y_base);
            proj.validate_span(
                crate::layout::AxisSide::Bottom,
                (s_lo, s_hi),
                (lo_x, hi_x),
                s_lo < s_hi,
                "ridgeline polygon support",
            )?;
            pts.push(Point2D::new(hi_x, hi_y));
            pts.push(Point2D::new(lo_x, lo_y));

            let mut tag = PrimaryMarkTag::role(ElementRole::DensityFill).with_group(gk.clone());
            tag.member_rows.clone_from(&member_rows);
            payload.polygon_tagged(pts, fill.clone(), tag)?;
        }
    }

    payload.retain(layout, context)
}
