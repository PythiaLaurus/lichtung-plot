//! Grid placement for authored and routed guides, retaining the original guide owner.

use crate::decorations::legend::discrete::{GuideSlot, PreparedGuide};
use crate::decorations::legend::{GuidePlacement, Legend, LegendDrawPlan};
use crate::layout::fit::{FitOutcome, FitScope};
use crate::layout::{AddressRole, PaintRole, PixelRect};
use crate::text::TextRequestContext;
use crate::Result;

pub(super) struct GuidePanelPlan {
    pub(super) anchor: usize,
    pub(super) role: PaintRole,
    pub(super) layer: String,
    pub(super) draw: LegendDrawPlan,
}

pub(crate) struct GuidePanel {
    pub(super) slot: GuideSlot,
    placement: GuidePlacement,
    intrinsics: std::sync::OnceLock<((f64, f64), f64)>,
}

impl GuidePanel {
    pub(super) fn new(
        index: usize,
        columns: usize,
        group: &crate::guides::LegendGroup,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Self> {
        let owner = FitScope::root()
            .child(AddressRole::CanvasGrid, 0)?
            .child(AddressRole::CanvasCell, index)?
            .address;
        let slot = GuideSlot {
            descriptor: PreparedGuide::authored(
                group,
                (index / columns, index % columns),
                theme,
                operation,
            )?,
            owner,
        };
        Ok(Self::from_slot(slot, group.orientation))
    }

    pub(super) fn from_slot(slot: GuideSlot, orientation: crate::coordinates::Orientation) -> Self {
        Self {
            slot,
            placement: GuidePlacement::Outside {
                horizontal: orientation == crate::coordinates::Orientation::Horizontal,
            },
            intrinsics: std::sync::OnceLock::new(),
        }
    }

    // First read is after the root font census. All assignments use the same theme.
    pub(super) fn intrinsics(
        &self,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<((f64, f64), f64)> {
        if let Some(value) = self.intrinsics.get() {
            return Ok(*value);
        }
        let value = Legend::panel_intrinsics(&self.slot, self.placement, request)?;
        Ok(*self.intrinsics.get_or_init(|| value))
    }

    pub(super) fn select(
        &self,
        anchor: usize,
        cell: PixelRect,
        request: &TextRequestContext<'_, '_>,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<FitOutcome<GuidePanelPlan>> {
        let legend = match self.measure(cell.width(), Some(cell.height()), request)? {
            FitOutcome::Measured(legend) => legend,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        let bounds = legend.box_at(cell.x0, cell.y1 - legend.allocation_height())?;
        let resolved = crate::decorations::plan::ResolvedLegend { legend, bounds };
        resolved.observe_feedback(round, resolved.legend.available_width())?;
        Ok(FitOutcome::Measured(GuidePanelPlan {
            anchor,
            role: if self.slot.owner.leaf_role() == AddressRole::CanvasSharedLegend {
                PaintRole::SharedLegend
            } else {
                PaintRole::Legend
            },
            layer: format!("panel-{anchor}-legend"),
            draw: resolved.legend.select(bounds)?,
        }))
    }

    pub(super) fn measure(
        &self,
        width: f64,
        height: Option<f64>,
        request: &TextRequestContext<'_, '_>,
    ) -> Result<FitOutcome<Legend>> {
        Legend::measure_assigned(
            self.slot.descriptor.clone(),
            (width, height),
            self.placement,
            false,
            request,
            &mut false,
            &FitScope::new(&self.slot.owner, 0),
        )
    }
}
