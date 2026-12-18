//! Compare selected primary displays without evaluating a locator, formatter
//! or projection. Draw-time positions are the accepted, quantized coordinates.
use super::{
    AxisSide, AxisSystemPlan, FrozenAxisPlan, PlannedTextPlacement, Point2D, Projection,
    ResolvedTextPlan,
};
use crate::layout::kernel::nearest_spatial_quanta as quanta;

type Label = (ResolvedTextPlan, PlannedTextPlacement);

fn displayed(label: &Label) -> &str {
    &label.0.source
}

impl AxisSystemPlan {
    pub(crate) fn has_display(&self, side: usize, title: bool) -> bool {
        let axis = self.frozen_axis(side);
        self.component_visible[side]
            && if title {
                axis.title.is_some()
            } else {
                (axis.tick_style.is_some()
                    && (!axis.ticks.is_empty() || !axis.minor_ticks.is_empty()))
                    || axis.ticks.iter().any(|tick| tick.label.is_some())
                    || axis.minor_ticks.iter().any(|(_, _, label)| label.is_some())
            }
    }

    pub(crate) fn display_conflict(
        &self,
        other: &Self,
        side: usize,
    ) -> crate::Result<Option<&'static str>> {
        let (a, b) = (&self.projection, &other.projection);
        let horizontal = side == 0;
        let edge = if horizontal {
            AxisSide::Bottom
        } else {
            AxisSide::Left
        };
        let mapping = a.axis_mapping(edge);
        let peer = b.axis_mapping(edge);
        if [a.x_range, a.y_range][side] != [b.x_range, b.y_range][side]
            || mapping.scaled_range != peer.scaled_range
            || a.category_counts[side] != b.category_counts[side]
        {
            return Ok(Some("different projected windows"));
        }
        if mapping.scale != peer.scale
            || mapping.breaks != peer.breaks
            || mapping.reversed != peer.reversed
            || a.coordinates() != b.coordinates()
            || a.coord_projected_ranges() != b.coord_projected_ranges()
            || a.transforms
                .as_ref()
                .and_then(|t| t.slot_remap[side].as_deref())
                != b.transforms
                    .as_ref()
                    .and_then(|t| t.slot_remap[side].as_deref())
        {
            return Ok(Some("different projection, breaks or direction"));
        }
        let offset = |p: &Projection, point: Point2D| {
            let area = p.panel_box();
            quanta(if horizontal {
                point.x - area.x0
            } else {
                point.y - area.y0
            })
        };
        let coincident = |left: Point2D, right: Point2D| -> crate::Result<bool> {
            Ok(offset(a, left)? == offset(b, right)?)
        };
        if !self
            .frozen_axis(side)
            .same_display(other.frozen_axis(side), coincident)?
        {
            return Ok(Some("different selected ticks, labels or context"));
        }
        Ok(None)
    }
}

impl FrozenAxisPlan {
    fn same_display(
        &self,
        other: &Self,
        coincident: impl Fn(Point2D, Point2D) -> crate::Result<bool>,
    ) -> crate::Result<bool> {
        if self.tick_style.is_some() != other.tick_style.is_some()
            || self.ticks.len() != other.ticks.len()
            || self.minor_ticks.len() != other.minor_ticks.len()
            || self.temporal_context.as_ref().map(displayed)
                != other.temporal_context.as_ref().map(displayed)
            || !self
                .explanations
                .iter()
                .map(|(role, label)| (role, displayed(label)))
                .eq(other
                    .explanations
                    .iter()
                    .map(|(role, label)| (role, displayed(label))))
        {
            return Ok(false);
        }
        for (a, b) in self.ticks.iter().zip(&other.ticks) {
            crate::operation::check()?;
            if !coincident(a.segment[0], b.segment[0])?
                || a.label.as_ref().map(displayed) != b.label.as_ref().map(displayed)
            {
                return Ok(false);
            }
        }
        for ((i, left, a), (j, right, b)) in self.minor_ticks.iter().zip(&other.minor_ticks) {
            crate::operation::check()?;
            if i != j
                || !coincident(left[0], right[0])?
                || a.as_ref().map(displayed) != b.as_ref().map(displayed)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
