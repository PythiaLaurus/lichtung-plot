//! Grid-owned ruler measurements. The spine and both endpoint bands belong
//! inside this allocation; they do not create plot gutters in adjacent cells.
use super::{Canvas, Root};
use crate::coordinates::{AxisSide, AxisSource};
use crate::layout::fit::{self, FitKind, FitOutcome, FitScope};
use crate::layout::kernel::{FeedbackRound, PreparedStage};
use crate::layout::panel::AxisPanelPlan;
use crate::layout::{
    AddressRole, Axis, ComponentAddress, PixelRect, PreparedTextRequirement, PreparedTextRole,
};
use crate::numeric::{context::OwnerInfo, source::NumericBinding};
use crate::text::TextRequestContext;
use crate::{Error, Result};

#[derive(Clone, Copy)]
pub(crate) struct AxisIntrinsics {
    hard: f64,
    preferred: f64,
}

impl AxisSource {
    pub(super) fn address(&self, cell: &ComponentAddress) -> Result<ComponentAddress> {
        cell.child(
            match self.side {
                AxisSide::Bottom => AddressRole::AxisBottom,
                AxisSide::Top => AddressRole::AxisTop,
                AxisSide::Left => AddressRole::AxisLeft,
                AxisSide::Right => AddressRole::AxisRight,
            },
            0,
        )
    }

    pub(super) fn census(
        &self,
        cell: &ComponentAddress,
        theme: &TextRequestContext<'_, '_>,
        requirements: &mut Vec<PreparedTextRequirement>,
        stage: &mut PreparedStage<'_>,
    ) -> Result<()> {
        if !self.visible {
            return Ok(());
        }
        let owner = self.address(cell)?;
        PreparedTextRequirement::push_authored(
            requirements,
            owner.clone(),
            PreparedTextRole::AxisTitle,
            self.title.as_ref(),
            &theme.typography.axes.axis_title,
            false,
            Some(stage),
        )?;
        crate::layout::text::push_axis_ticks(
            requirements,
            &owner,
            &self.spec,
            None,
            theme.tick_text_appearance(self.orientation()),
            Some(stage),
        )
    }

    pub(super) fn intrinsics(
        &self,
        theme: &TextRequestContext<'_, '_>,
        size: crate::layout::RootRequest,
    ) -> Result<AxisIntrinsics> {
        let mut hard = 1. / 1024.;
        if !self.visible {
            return Ok(AxisIntrinsics {
                hard,
                preferred: hard,
            });
        }
        let vertical = !self.side.is_horizontal();
        if let Some(title) = &self.title {
            hard = Axis::title_minimum(theme, title, vertical)?.max(hard);
        }
        if self.spec.has_exact() {
            hard = hard.max(Axis::exact_minimum(
                theme,
                self.spec.exact_labels(),
                theme.tick_text_appearance(self.orientation()),
                usize::from(vertical),
            )?);
        }
        // A fixed spine must not ask for an unused default font when
        // every exact label has its own complete appearance.
        if size.exact_width().is_some() && (!vertical || !size.automatic_height()) {
            return Ok(AxisIntrinsics {
                hard,
                preferred: hard,
            });
        }
        let ch = theme
            .measure_text(
                "0",
                &theme.typography.axes.tick_label,
                crate::layout::PhysicalTextAlignment::Start,
                "independent axis 66ch preference",
                false,
            )?
            .width();
        Ok(AxisIntrinsics {
            hard,
            preferred: hard.max(66. * ch),
        })
    }

    fn plan(
        &self,
        root: &Root<'_>,
        cell: (usize, usize),
        panel: PixelRect,
        scope: &FitScope,
    ) -> Result<FitOutcome<Option<AxisPanelPlan>>> {
        let owner = OwnerInfo {
            kind: None,
            canvas: Some(cell),
            shared: false,
            layer_slot: crate::elements::LayerSlot::Primary,
            facet: None,
            original_facet: None,
            scope: None,
            alpha_guide: None,
            matrix_variable: None,
        };
        let binding = NumericBinding {
            operation: &root.operation,
            owner: &owner,
            plot_id: None,
        };
        fit::outcome(self.measure(panel, &root.request(), binding, scope)).map_err(|error| {
            error.with_prefix(&format!("Canvas {cell:?} {} axis", self.side.as_str()))
        })
    }

    pub(super) fn minimum(
        &self,
        intrinsic: AxisIntrinsics,
        cell: &ComponentAddress,
        round: &FeedbackRound,
    ) -> Result<(f64, f64)> {
        let [left, right, bottom, top] = round.assigned_axis_gutters(&self.address(cell)?);
        let (width, height) = if self.side.is_horizontal() {
            (intrinsic.hard, 1. / 1024.)
        } else {
            (1. / 1024., intrinsic.hard)
        };
        Ok((width + left + right, height + bottom + top))
    }

    pub(super) fn preferred_width(
        &self,
        intrinsic: AxisIntrinsics,
        root: &Root<'_>,
        cell: (usize, usize),
        address: &ComponentAddress,
    ) -> Result<FitOutcome<f64>> {
        if self.side.is_horizontal() {
            return Ok(FitOutcome::Measured(intrinsic.preferred));
        }
        // Root width is selected once. A vertical ruler must contribute its
        // actual formatted label and title thickness before that selection.
        let scope = FitScope::new(&self.address(address)?, 0);
        let panel = PixelRect::new(0., 1., 0., intrinsic.preferred);
        Ok(match self.plan(root, cell, panel, &scope)? {
            FitOutcome::Miss(reason) => FitOutcome::Miss(reason),
            FitOutcome::Measured(Some(plan)) => {
                let [left, right, ..] = plan.requirements(None)?;
                let outward = crate::layout::kernel::required_length;
                FitOutcome::Measured(outward(left)? + outward(right)? + 1. / 1024.)
            }
            FitOutcome::Measured(None) => FitOutcome::Measured(intrinsic.hard),
        })
    }

    pub(super) fn preferred_height(
        &self,
        intrinsic: AxisIntrinsics,
        cell: &ComponentAddress,
        round: &FeedbackRound,
    ) -> Result<f64> {
        if self.side.is_horizontal() {
            return Ok(0.);
        }
        let [_, _, bottom, top] = round.assigned_axis_gutters(&self.address(cell)?);
        Ok(intrinsic.preferred + bottom + top)
    }
}

pub(super) struct AxisPanel {
    pub anchor: usize,
    pub plan: Option<AxisPanelPlan>,
}

impl Canvas {
    pub(super) fn measure_axes(
        &self,
        root: &Root<'_>,
        cells: &[Option<PixelRect>],
        grid: &ComponentAddress,
        round: &mut FeedbackRound,
        content_sizing: bool,
    ) -> Result<FitOutcome<Vec<AxisPanel>>> {
        let mut axes = Vec::new();
        for (index, cell) in cells.iter().enumerate() {
            let Some(source) = self.placements.axis(index) else {
                continue;
            };
            let address = source.address(
                &grid.child(
                    AddressRole::CanvasCell,
                    u32::try_from(index)
                        .map_err(|_| Error::Render("Canvas axis index overflow".into()))?,
                )?,
            )?;
            let scope = FitScope::new(&address, 0);
            let cell = cell.expect("independent axis allocation");
            round.begin_owner(&address)?;
            round.observe_box(cell)?;
            let [left, right, bottom, top] = round.assigned_axis_gutters(&address);
            let inset = PixelRect::new(
                cell.x0 + left,
                cell.x1 - right,
                cell.y0 + bottom,
                cell.y1 - top,
            );
            if inset.width() <= 0. || inset.height() <= 0. {
                return Ok(FitOutcome::Miss(
                    scope.failure(FitKind::Tick, "axis decorations leave no spine"),
                ));
            }
            let plan = match source.plan(
                root,
                (index / self.columns, index % self.columns),
                inset,
                &scope,
            )? {
                FitOutcome::Measured(plan) => plan,
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            };
            if let Some(axis) = &plan {
                let bands = axis.requirements(Some(round))?;
                if let Some(request) =
                    round.request_axis_gutters(&address, &address, bands, content_sizing)?
                {
                    round.miss(
                        &address,
                        FitKind::Tick,
                        &[Some(request)],
                        "independent axis requires measured tick and title bands",
                    )?;
                }
            }
            fit::reserve(&mut axes, 1, "Canvas axes")?;
            axes.push(AxisPanel {
                anchor: index,
                plan,
            });
        }
        Ok(FitOutcome::Measured(axes))
    }
}
