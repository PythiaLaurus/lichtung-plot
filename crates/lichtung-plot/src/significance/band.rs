//! Pairwise comparisons beyond the measured value-axis edge.

use super::{label_footprint, BracketMetrics, ResolvedComparison, SignificancePlan};
use crate::{
    layout::{
        fit::{FitScope, PlanError},
        kernel::SpatialRounding,
        AxisSystemPlan, PixelRect, Projection,
    },
    render::{backend::PlannedSignificanceCall, geometry::GeometrySnapshot},
    theme::spacing::ExactLength,
    Result,
};

#[derive(Debug)]
pub(super) struct Band {
    horizontal: bool,
    reversed: bool,
    thickness: f64,
}

impl Band {
    pub(super) fn measure(
        comparisons: &mut [ResolvedComparison],
        levels: usize,
        metrics: &BracketMetrics,
        horizontal: bool,
        reversed: bool,
        clearance: f64,
    ) -> Result<(Self, Vec<f64>)> {
        let half_pen = ExactLength::pixels(clearance)?;
        let mut heights = vec![0_f64; levels];
        for comparison in comparisons {
            let bounds = label_footprint(&comparison.label.plan, horizontal)?;
            let (start, end) = if horizontal {
                (bounds.x0, bounds.x1)
            } else {
                (bounds.y0, bounds.y1)
            };
            let inward = if reversed { end } else { -start };
            let outward = if reversed { -start } else { end };
            // The measured label may extend on both sides of its anchor.
            // Keep the original glyph orientation on either side of the axis.
            let gap = metrics
                .label_gap
                .add_length(&half_pen)
                .add_pixels(inward.max(0.))?
                .pixels_rounded(SpatialRounding::Ceil)?;
            comparison.adjusted_gap = Some(gap);
            heights[comparison.level] = heights[comparison.level].max(gap + outward.max(0.));
        }
        let tip = metrics.tick_height.add_length(&half_pen);
        let mut edge = metrics.data_gap.clone();
        let mut previous: Option<ExactLength> = None;
        let mut positions = Vec::new();
        crate::data::source::reserve_source(&mut positions, levels)?;
        for height in heights {
            let mut line = edge.add_length(&tip);
            if let Some(last) = previous {
                let minimum = last.add_length(&metrics.level_step);
                if line.compare(&minimum).is_lt() {
                    line = minimum;
                }
            }
            positions.push(line.pixels_rounded(SpatialRounding::NearestEven)?);
            edge = line.add_pixels(height)?.add_length(&half_pen);
            previous = Some(line);
        }
        let thickness = edge
            .add_length(&metrics.panel_padding)
            .pixels_rounded(SpatialRounding::Ceil)?;
        Ok((
            Self {
                horizontal,
                reversed,
                thickness,
            },
            positions,
        ))
    }
}

impl SignificancePlan {
    pub(crate) fn is_outside(&self) -> bool {
        self.band.is_some()
    }

    pub(crate) fn inside_brackets(&self) -> &[super::PlannedSignificanceBracket] {
        if self.is_outside() {
            &[]
        } else {
            &self.brackets
        }
    }

    /// Offset the packed band once, after primary and secondary axes have
    /// supplied their actual edge requirements. Parent grids consume the
    /// combined requirement through their normal feedback path.
    pub(crate) fn install_outside(
        &mut self,
        axes: &mut AxisSystemPlan,
        projection: &Projection,
        scope: &FitScope,
    ) -> std::result::Result<(), PlanError> {
        let Some(band) = &self.band else {
            return Ok(());
        };
        let mut space = axes.requirements();
        let panel = projection.panel_box();
        let (origin, reserve) = match (band.horizontal, band.reversed) {
            (true, true) => (panel.x0, &mut space.left),
            (true, false) => (panel.x1, &mut space.right),
            (false, true) => (panel.y0, &mut space.bottom),
            (false, false) => (panel.y1, &mut space.top),
        };
        let sign = if band.reversed { -1. } else { 1. };
        let start = origin + sign * *reserve;
        *reserve += band.thickness;
        let end = origin + sign * *reserve;
        axes.reserve_edge_space(space);
        for bracket in &mut self.brackets {
            bracket.geometry.y = start + sign * bracket.geometry.y;
        }
        let containing = if band.horizontal {
            PixelRect::new(start.min(end), start.max(end), panel.y0, panel.y1)
        } else {
            PixelRect::new(panel.x0, panel.x1, start.min(end), start.max(end))
        };
        super::validate_packing(&mut self.brackets, containing, band.horizontal, scope)
    }

    pub(crate) fn record_outside(&self, chrome: &mut GeometrySnapshot) -> Result<()> {
        if self.is_outside() {
            for bracket in &self.brackets {
                chrome.bracket(PlannedSignificanceCall {
                    capture: None,
                    bracket: &bracket.geometry,
                    style: &bracket.style,
                    label: &bracket.label,
                })?;
            }
        }
        Ok(())
    }
}
