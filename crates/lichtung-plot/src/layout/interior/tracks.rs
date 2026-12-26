//! Shared quantized track assignment for the closed scientific Grid producers.

use crate::layout::fit::{self, FitScope, PlanError};
use crate::layout::kernel::{
    allocate_grid_axis, nearest_spatial_quanta, GridRequirement, TrackSpec,
};
use crate::Error;

/// A producer's nominal category slots are adjusted to measured track
/// midpoints. Keep the data positions in source order even on reversed axes.
pub(super) fn apply_bands(
    axis: &mut crate::layout::Axis,
    projection: &crate::layout::Projection,
    edges: &[(f64, f64)],
    width: f64,
) -> crate::Result<()> {
    if axis.ticks.len() != edges.len() {
        return Err(Error::Render("row axis and assigned bands differ".into()));
    }
    let panel = projection.panel_box();
    let reversed = projection.y_reversed();
    for (tick, &(low, high)) in axis.ticks.iter_mut().zip(edges) {
        let middle = f64::midpoint(low, high);
        let distance = if reversed {
            panel.y1 - middle
        } else {
            middle - panel.y0
        };
        tick.position = distance / panel.height() * projection.y_range().1;
    }
    axis.assigned_tick_width = Some(width);
    axis.assigned_cells = Some(crate::data::source::collect_source(
        edges.iter().copied().map(Ok),
    )?);
    Ok(())
}

pub(crate) fn projection(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    x: (f64, f64),
    y: (f64, f64),
    panel: crate::layout::PixelRect,
) -> crate::Result<crate::layout::Projection> {
    let (axis, _) = registered.local_ticks(0);
    crate::layout::Projection::new(x, y, panel.as_tuple()).with_axis_transforms(
        axis.scale.clone(),
        crate::coordinates::AxisScale::Linear,
        axis.reversed,
        registered.local_ticks(1).0.reversed,
        crate::data::source::collect_source(axis.breaks.iter().copied().map(Ok))?,
        Vec::new(),
        crate::coordinates::Aspect::Auto,
    )
}

#[expect(
    clippy::cast_precision_loss,
    reason = "root-bounded spatial quanta convert exactly to CSS pixels"
)]
fn pixels(value: i64) -> f64 {
    value as f64 / 1024.0
}

pub(crate) fn assign(
    base: &[TrackSpec],
    edges: (f64, f64),
    gap: f64,
    reverse: bool,

    scope: &FitScope,
) -> Result<Vec<(f64, f64)>, PlanError> {
    let lower = nearest_spatial_quanta(edges.0)?;
    let upper = nearest_spatial_quanta(edges.1)?;
    let span = upper
        .checked_sub(lower)
        .ok_or_else(|| Error::Render("scientific track span overflow".into()))?;
    let gap = crate::layout::kernel::ceil_spatial_quanta(gap)?;
    let children: [GridRequirement<'_>; 0] = [];
    let allocated = fit::measured(allocate_grid_axis(
        base,
        &children,
        span,
        [0, 0],
        gap,
        None,
        &[],
        true,
        scope,
    ))?;
    let mut bounds = Vec::new();
    crate::data::source::reserve_source(&mut bounds, base.len())?;
    let mut position = if reverse { upper } else { lower };
    for (index, size) in allocated.sizes.into_iter().enumerate() {
        let next = if reverse {
            position.checked_sub(size)
        } else {
            position.checked_add(size)
        }
        .ok_or_else(|| Error::Render("scientific track edge overflow".into()))?;
        bounds.push(if reverse {
            (pixels(next), pixels(position))
        } else {
            (pixels(position), pixels(next))
        });
        if index + 1 != base.len() {
            position = if reverse {
                next.checked_sub(gap)
            } else {
                next.checked_add(gap)
            }
            .ok_or_else(|| Error::Render("scientific track gap overflow".into()))?;
        }
    }
    Ok(bounds)
}
