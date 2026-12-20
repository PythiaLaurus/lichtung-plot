//! Native Heatmap guide measured by the single sectioned-guide owner.

use crate::decorations::legend::{Legend, LegendDrawPlan};
use crate::layout::fit::{FitScope, PlanError};
use crate::layout::PixelRect;
use crate::Error;

pub(super) fn measure(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    panel: PixelRect,
    minimum: f64,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,

    content_plot: Option<&crate::spec::PlotMeasureContext<'_, '_>>,
) -> Result<(PixelRect, Legend), PlanError> {
    let descriptor = crate::orchestrator::registration::guide_descriptor(registered)?
        .ok_or_else(|| Error::Render("native Heatmap guide was not prepared".into()))?;
    let (mut body, guide) = crate::layout::interior::guide::native_right(
        descriptor,
        panel,
        minimum,
        theme,
        scope,
        content_plot,
    )?;
    let fraction = theme.legend.get_gradient_lengths().get_heatmap_fraction();
    let (Some(fraction), Some(ramp)) = (fraction, guide.heatmap_ramp()?) else {
        return Ok((body, guide));
    };
    // Measure all non-ramp content once. Keep the title, end labels, caps,
    // missing key and explanation outside the matched array, even with a frame.
    let bottom = ramp.y0;
    let top = guide.allocation_height() - ramp.y1;
    let height = body.height();
    let available = height - bottom - top;
    let length = crate::theme::spacing::ExactLength::pixels(available * fraction)?
        .pixels_rounded(crate::layout::kernel::SpatialRounding::Floor)?;
    let guide = guide.with_ramp_length(height, length, theme, scope)?;
    body.y0 += bottom;
    body.y1 -= top;
    Ok((body, guide))
}

pub(super) fn select(guide: &Legend, body: PixelRect) -> Result<LegendDrawPlan, Error> {
    let offset = if guide.metrics.heatmap_fraction().is_some() {
        guide
            .heatmap_ramp()?
            .map(|ramp| f64::midpoint(ramp.y0, ramp.y1))
    } else {
        None
    }
    .unwrap_or_else(|| guide.allocation_height() / 2.);
    let bounds = guide.box_at(
        body.x1 + guide.metrics.outside_gap,
        f64::midpoint(body.y0, body.y1) - offset,
    );
    guide.select(bounds?)
}
