//! `lichtung-plot::plots::ridgeline` — stacked density profiles along vertical
//! category baselines.
//!
//! Shares all sample KDE preparation, supplied `DensityProfiles` handling,
//! `grid_scope`/`profile_scope` partitioning, exact integral normalization,
//! and unit conversion with `plots::violin`. Owns ridgeline-specific baseline
//! overlap geometry, painter's order, and `ElementRole::DensityFill` emission.

#![allow(clippy::cast_precision_loss)]

use std::cmp::Reverse;

use crate::builder::PlotDescription;
use crate::elements::{primary_emit::PrimaryMarkTag, ElementRole};
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::Layout;
use crate::plots::categorical_distribution::{DistributionPayload, PreparedDistribution};
use crate::plots::violin::PreparedViolin;
use crate::render::backend::Point2D;
use crate::spec::{PlotMeasureContext, RidgelineSpec};

/// Compute the vertical slot range `(0.0, top)` for `category_count` baselines
/// so that the top-most ridge (`baseline = n - 0.5`, `peak = baseline + peak_height`)
/// is never clipped by the panel boundary while preserving exact baseline spacing `1.0`
/// and `baseline_spacing / peak_height == 1.0 - overlap`.
#[must_use]
pub(crate) fn y_slot_range(category_count: usize, spec: &RidgelineSpec) -> (f64, f64) {
    let n = category_count as f64;
    if category_count == 0 {
        return (0.0, 0.0);
    }
    let top_baseline = (category_count - 1) as f64 + 0.5;
    // Small headroom (5% of peak height) ensures outline strokes at the top crest are not clipped.
    let top = (top_baseline + spec.peak_height() * 1.05).max(n);
    (0.0, top)
}

/// Measure and project ridgeline polygons using the shared `PreparedViolin` profiles.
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
    let mut payload = DistributionPayload::new(layout.projection.panel_box());

    // Paint from highest baseline (top) down to lowest baseline (bottom) so
    // foreground ridges occlude background ridges cleanly when overlap > 0.
    let mut order: Vec<usize> = (0..prepared.profiles.len()).collect();
    order.sort_by_key(|&idx| {
        let p = &prepared.profiles[idx];
        (Reverse(p.x_index), p.full_series_index, idx)
    });

    for idx in order {
        let profile = &prepared.profiles[idx];
        if prepared.supplied.is_none() {
            if let Some(obs) = &profile.observations {
                payload.aggregate(chart, sources.as_ref(), obs)?;
            }
        }
        let proj = proj.for_mark_slot(profile.x_index);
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

        let mut pts = Vec::new();
        crate::data::source::reserve_source(&mut pts, profile.grid.len() + 2)?;
        for (&gx, &q) in profile.grid.iter().zip(&profile.display_widths) {
            let (px, py) = proj.project(gx, y_base + q * peak_height);
            pts.push(Point2D::new(px, py));
        }
        let (hi_x, hi_y) = proj.project(p_hi, y_base);
        let (lo_x, lo_y) = proj.project(p_lo, y_base);
        proj.validate_span(
            crate::layout::AxisSide::Bottom,
            (p_lo, p_hi),
            (lo_x, hi_x),
            p_lo < p_hi,
            "ridgeline polygon support",
        )?;
        pts.push(Point2D::new(hi_x, hi_y));
        pts.push(Point2D::new(lo_x, lo_y));

        payload.polygon_tagged(
            pts,
            fill,
            PrimaryMarkTag::role(ElementRole::DensityFill).with_group(gk),
        )?;
    }

    payload.retain(layout, context)
}
