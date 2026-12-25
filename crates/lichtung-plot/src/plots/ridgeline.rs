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

use num_bigint::BigInt;

use crate::builder::PlotDescription;
use crate::coordinates::scale::{clip_polygon_axis, split_polygon_by_breaks};
use crate::data::{GroupKey, SourceRows};
use crate::elements::{primary_emit::PrimaryMarkTag, ElementRole};
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::layout::Layout;
use crate::numeric::binary::BinarySum;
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

fn ensure_finite_polygon(points: &[[f64; 2]]) -> crate::Result<()> {
    for &[x, y] in points {
        if !x.is_finite() || !y.is_finite() {
            return Err(crate::Error::Data(
                "ridgeline polygon clip produced non-finite coordinates".into(),
            ));
        }
    }
    Ok(())
}

/// Exact non-zero area check in physical coordinates using `BinarySum::add_product`,
/// avoiding catastrophic cancellation or overflow under large origin shifts.
fn has_positive_area(points: &[[f64; 2]]) -> crate::Result<bool> {
    ensure_finite_polygon(points)?;
    if points.len() < 3 {
        return Ok(false);
    }
    let mut twice_area = BinarySum::new();
    let mut a = points[points.len() - 1];
    for &b in points {
        crate::operation::check()?;
        twice_area.add_product(a[0], b[1]);
        twice_area.add_product(-b[0], a[1]);
        a = b;
    }
    Ok(twice_area.finish() != BigInt::ZERO)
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
        .map(|value| {
            value
                .info()
                .bound_domain(crate::data::DomainSlot::ProfileCurves)
        })
        .transpose()?;
    let (x_lo, x_hi) = (
        proj.x_range().0.min(proj.x_range().1),
        proj.x_range().0.max(proj.x_range().1),
    );
    let (y_lo, y_hi) = (
        proj.y_range().0.min(proj.y_range().1),
        proj.y_range().0.max(proj.y_range().1),
    );
    let y_reversed = proj.y_reversed();
    let mut payload = DistributionPayload::new(proj.panel_box());

    // Paint from highest screen baseline down to lowest so foreground ridges
    // occlude background ridges cleanly under both categorical and native_scale
    // baselines when overlap > 0, even if a baseline lies inside a y-axis break.
    let mut order: Vec<(usize, f64)> = Vec::with_capacity(prepared.profiles.len());
    for (idx, p) in prepared.profiles.iter().enumerate() {
        #[expect(
            clippy::cast_precision_loss,
            reason = "category slot indices are bounded admitted levels"
        )]
        let y_base = p.x_index as f64 + 0.5;
        let y_base_phys = proj.for_mark_slot(p.x_index).remap_axis_value(1, y_base)?;
        order.push((idx, y_base_phys));
    }
    order.sort_by(|&(ai, ay), &(bi, by)| {
        let primary = if y_reversed {
            ay.total_cmp(&by)
        } else {
            by.total_cmp(&ay)
        };
        primary.then_with(|| {
            let pa = &prepared.profiles[ai];
            let pb = &prepared.profiles[bi];
            (Reverse(pa.x_index), pa.full_series_index, ai).cmp(&(
                Reverse(pb.x_index),
                pb.full_series_index,
                bi,
            ))
        })
    });

    for (idx, y_base_phys) in order {
        let profile = &prepared.profiles[idx];
        let is_supplied = prepared.supplied.is_some();
        if is_supplied {
            payload.supplied_profile_aggregate(chart, &profile.source_rows, supplied_domain)?;
        } else if let Some(obs) = &profile.observations {
            payload.aggregate(chart, sources.as_ref(), obs)?;
        }
        if profile.grid.len() < 2 {
            continue;
        }

        let slot_proj = proj.for_mark_slot(profile.x_index);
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
        let gk = Some(if let Some(profiles) = &prepared.supplied {
            profiles.groups().keys()[profile.source_rows[0]].clone()
        } else if let Some(sk) = &profile.series_key {
            GroupKey::tuple([profile.category_key.clone(), sk.clone()])
        } else {
            GroupKey::single(profile.category_key.clone())
        });
        let member_rows = profile_member_rows(chart, profile, is_supplied)?;

        let mut face = Vec::new();
        crate::data::source::reserve_source(&mut face, profile.grid.len() + 2)?;
        for (&gx, &q) in profile.grid.iter().zip(&profile.display_widths) {
            let gy = slot_proj.remap_axis_value(1, y_base + q * peak_height)?;
            face.push([gx, gy]);
        }
        face.push([profile.grid[profile.grid.len() - 1], y_base_phys]);
        face.push([profile.grid[0], y_base_phys]);

        let face = clip_polygon_axis(&face, 0, x_lo, true);
        let face = clip_polygon_axis(&face, 0, x_hi, false);
        let face = clip_polygon_axis(&face, 1, y_lo, true);
        let face = clip_polygon_axis(&face, 1, y_hi, false);
        ensure_finite_polygon(&face)?;
        if face.len() < 3 {
            continue;
        }

        for piece in split_polygon_by_breaks(face, proj.x_breaks(), proj.y_breaks())? {
            if !has_positive_area(&piece)? {
                continue;
            }
            let mut pts = Vec::new();
            crate::data::source::reserve_source(&mut pts, piece.len())?;
            let mut span_lo = f64::INFINITY;
            let mut span_hi = f64::NEG_INFINITY;
            let mut screen_lo = 0.0;
            let mut screen_hi = 0.0;
            for [gx, gy] in piece {
                let (px, py) = proj.try_project_physical(gx, gy)?;
                if gx < span_lo {
                    span_lo = gx;
                    screen_lo = px;
                }
                if gx > span_hi {
                    span_hi = gx;
                    screen_hi = px;
                }
                pts.push(Point2D::new(px, py));
            }
            proj.validate_span(
                crate::layout::AxisSide::Bottom,
                (span_lo, span_hi),
                (screen_lo, screen_hi),
                span_lo < span_hi,
                "ridgeline polygon support",
            )?;

            let mut tag = PrimaryMarkTag::role(ElementRole::DensityFill).with_group(gk.clone());
            tag.member_rows.clone_from(&member_rows);
            payload.polygon_tagged(pts, fill.clone(), tag)?;
        }
    }

    payload.retain(layout, context)
}
