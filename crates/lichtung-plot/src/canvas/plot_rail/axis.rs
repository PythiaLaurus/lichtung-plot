//! One native ruler pinned to the parallel edges of a measured Plot area.
use std::sync::{Arc, OnceLock};

use crate::canvas::axis::AxisIntrinsics;
use crate::coordinates::{AxisSide, AxisSource};
use crate::font::canonical::OperationContext;
use crate::layout::canvas::MINIMUM_PANEL_SPAN;
use crate::layout::fit::{self, FitKind, FitOutcome, FitScope};
use crate::layout::kernel::{FeedbackKind, FeedbackRound};
use crate::layout::panel::AxisPanelPlan;
use crate::layout::{ComponentAddress, DisplayTick, PanelPath, PixelRect, RootRequest};
use crate::numeric::context::OwnerInfo;
use crate::numeric::source::NumericBinding;
use crate::orchestrator::registration::PlotRegistration;
use crate::text::TextRequestContext;
use crate::{Error, Result};

pub(crate) struct AxisRail {
    pub(super) source: Arc<AxisSource>,
    pub(super) categories: Vec<DisplayTick>,
    owner: OwnerInfo,
    plot: ComponentAddress,
    address: ComponentAddress,
    sizing: RootRequest,
    intrinsic: OnceLock<RulerMetrics>,
}

struct RulerMetrics {
    axis: AxisIntrinsics,
    ends: [f64; 2],
}

impl AxisRail {
    pub(super) fn new(
        source: &Arc<AxisSource>,
        registered: &PlotRegistration<'_>,
        index: usize,
        cell: &ComponentAddress,
        sizing: RootRequest,
    ) -> Result<Self> {
        let mut owner = registered.scope.numeric_owner.try_copy()?;
        owner.component_rail = Some(
            u32::try_from(index).map_err(|_| Error::Render("axis rail index overflowed".into()))?,
        );
        owner.plot_occurrence = Some(registered.scope.id.slot);
        Ok(Self {
            source: Arc::clone(source),
            categories: source.category_ticks(None)?,
            owner,
            plot: registered.scope.address.clone(),
            address: source.address(cell)?,
            sizing,
            intrinsic: OnceLock::new(),
        })
    }

    fn binding<'a>(&'a self, operation: &'a OperationContext) -> NumericBinding<'a> {
        NumericBinding {
            operation,
            owner: &self.owner,
            plot_id: None,
        }
    }

    pub(super) fn prepare(
        &self,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
    ) -> Result<()> {
        let mut intrinsic = self.source.intrinsics_for_owner(
            request,
            &self.categories,
            self.sizing,
            operation,
            &self.owner,
        )?;
        let natural_span = if self.source.side.is_horizontal() {
            self.sizing.exact_width().is_none()
        } else {
            self.sizing.automatic_height()
        };
        let mut ends = [0.; 2];
        if natural_span {
            if let Some(span) = self.source.fixed_parallel_span(
                request,
                &self.categories,
                intrinsic.range,
                self.binding(operation),
                &FitScope::new(&self.address, 0),
            )? {
                intrinsic.preferred_span = intrinsic.preferred_span.max(span.spine);
                ends = span.ends;
            }
        }
        self.intrinsic
            .set(RulerMetrics {
                axis: intrinsic,
                ends,
            })
            .map_err(|_| Error::Render("axis rail intrinsics were already prepared".into()))
    }

    fn intrinsic(&self) -> &RulerMetrics {
        self.intrinsic
            .get()
            .expect("axis rail prepared before allocation")
    }

    pub(super) fn preferred_span(&self) -> (f64, [f64; 2]) {
        let metrics = self.intrinsic();
        (metrics.axis.preferred_span, metrics.ends)
    }

    /// Natural width uses the same vertical preference as a Canvas ruler.
    /// Assigned layout charges only the frozen axis bands, including inward ink.
    pub(crate) fn dimensions(&self, round: Option<&FeedbackRound>) -> ((f64, f64), (f64, f64)) {
        let i = self.intrinsic().axis;
        if !self.source.visible {
            return ((0., 0.), (0., 0.));
        }
        let [left, right, bottom, top] =
            round.map_or([0.; 4], |r| r.assigned_axis_gutters(&self.address));
        if self.source.side.is_horizontal() {
            let height = bottom + top;
            ((i.hard, height), (i.preferred_span, height))
        } else {
            let width = left + right;
            let preferred = if round.is_none() {
                i.preferred_width
            } else {
                width
            };
            ((width, i.hard), (preferred, i.preferred_span))
        }
    }

    // A single-channel projection uses only the parallel span. Give the
    // unused channel the smallest representable interval inward of the spine.
    fn panel(&self, track: PixelRect, area: PixelRect, round: &FeedbackRound) -> PixelRect {
        let [left, right, bottom, top] = round.assigned_axis_gutters(&self.address);
        let q = MINIMUM_PANEL_SPAN;
        match self.source.side {
            AxisSide::Bottom => {
                let y = track.y1 - top;
                PixelRect::new(area.x0, area.x1, y, y + q)
            }
            AxisSide::Top => {
                let y = track.y0 + bottom;
                PixelRect::new(area.x0, area.x1, y - q, y)
            }
            AxisSide::Left => {
                let x = track.x1 - right;
                PixelRect::new(x, x + q, area.y0, area.y1)
            }
            AxisSide::Right => {
                let x = track.x0 + left;
                PixelRect::new(x - q, x, area.y0, area.y1)
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one actual rail assignment carries the parent area, native text and numeric services and feedback"
    )]
    pub(super) fn select(
        &self,
        track: PixelRect,
        area: PixelRect,
        owner: &PanelPath,
        request: &TextRequestContext<'_, '_>,
        operation: &OperationContext,
        scope: &FitScope,
        round: &mut FeedbackRound,
        automatic_height: bool,
    ) -> Result<FitOutcome<Option<Box<AxisPanelPlan>>>> {
        round.begin_owner(&self.address)?;
        round.observe_box(track)?;
        let panel = self.panel(track, area, round);
        let plan = match fit::outcome(self.source.measure_standalone(
            panel,
            self.intrinsic().axis.range,
            &self.categories,
            request,
            self.binding(operation),
            owner,
            scope,
        ))? {
            FitOutcome::Measured(Some(plan)) => plan,
            FitOutcome::Measured(None) => return Ok(FitOutcome::Measured(None)),
            FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
        };
        let bands = plan.requirements(round)?;
        if let Some(change) =
            round.request_axis_gutters(&self.address, &self.address, bands, automatic_height)?
        {
            round.miss(
                &self.address,
                FitKind::Tick,
                &[Some(change)],
                "axis rail requires its measured bands",
            )?;
        }
        // The endpoints cannot move independently of the data area. Spend
        // existing plot margins first, including the pending host gutters.
        let mut extra = if self.source.side.is_horizontal() {
            [
                bands[0] - (area.x0 - track.x0),
                bands[1] - (track.x1 - area.x1),
                0.,
                0.,
            ]
        } else {
            [
                0.,
                0.,
                bands[2] - (area.y0 - track.y0),
                bands[3] - (track.y1 - area.y1),
            ]
        };
        let old = round.assigned_axis_gutters(&self.plot);
        let next = round.next_axis_gutters(&self.plot);
        for (i, value) in extra.iter_mut().enumerate() {
            *value = (*value - (next[i] - old[i]).max(0.)).max(0.);
        }
        if extra.iter().any(|v| *v > 0.) {
            let previous = round.insets(&self.plot, FeedbackKind::OwnedInk);
            let reserve = std::array::from_fn(|i| previous[i] + extra[i]);
            let change =
                round.request_insets(&self.address, &self.plot, FeedbackKind::OwnedInk, reserve)?;
            round.miss(
                &self.address,
                FitKind::Tick,
                &[change],
                "axis rail endpoint ink exceeds its track",
            )?;
        }
        Ok(FitOutcome::Measured(Some(Box::new(plan))))
    }
}
