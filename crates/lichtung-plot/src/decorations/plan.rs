//! Immutable panel and legend planning shared by every renderer.

use crate::Error;

use crate::decorations::legend::discrete::scoped::{GuideAllocation, GuideConsumption};
use crate::decorations::legend::discrete::GuideSlot;
use crate::decorations::legend::{GuidePlacement, Legend, LegendBox};
use crate::layout::fit::{FitFailure, FitScope};
use crate::layout::interior::{ClearanceAxis, DomainExpansion};
use crate::layout::kernel::{FeedbackKind, FeedbackRound, FitKind, FrameRequirements};
use crate::layout::AddressRole;
use crate::layout::ComponentAddress;
use crate::layout::PixelRect;
use crate::orchestrator::assignment::{
    GuideTrialChoice, PlotAssignmentChange, PlotMeasureAssignment, PlotMeasureAssignmentFactory,
};
use crate::render::geometry::GeometrySnapshot;
use crate::spec::{
    LegendClearance, LegendDefault, LegendPolicy, LegendPosition, PlotKind, PlotMeasureContext,
    PlotRenderResult,
};

pub(crate) mod children;

// Observe the panel-owned slot separately from native producers' right tracks.
#[cfg(test)]
thread_local! {
    pub(crate) static OUTER_GUIDE_MEASUREMENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LegendRole {
    Panel,
    Suppressed,
}

pub(crate) struct ResolvedLegend {
    pub(crate) legend: Legend,
    pub(crate) bounds: LegendBox,
}

/// One measured outside guide and its containing residual body share a single
/// owner-local gap and the same assigned-frame constraint.
pub(crate) struct AssignedGuideFrame {
    edge: LegendPosition,
    minimum_body: (f64, f64),
    gap: f64,
}

impl AssignedGuideFrame {
    pub(crate) const fn new(edge: LegendPosition, minimum_body: (f64, f64), gap: f64) -> Self {
        Self {
            edge,
            minimum_body,
            gap,
        }
    }

    fn horizontal(&self) -> bool {
        matches!(
            self.edge,
            LegendPosition::OutsideTopLeft
                | LegendPosition::OutsideTop
                | LegendPosition::OutsideTopRight
                | LegendPosition::OutsideBottomLeft
                | LegendPosition::OutsideBottom
                | LegendPosition::OutsideBottomRight
        )
    }

    fn vertical(&self) -> bool {
        matches!(
            self.edge,
            LegendPosition::OutsideLeftTop
                | LegendPosition::OutsideLeft
                | LegendPosition::OutsideLeftBottom
                | LegendPosition::OutsideRightTop
                | LegendPosition::OutsideRight
                | LegendPosition::OutsideRightBottom
        )
    }

    pub(crate) fn available(&self, cell: PixelRect, gutters: [f64; 4]) -> (f64, f64) {
        let horizontal = self.horizontal();
        (
            cell.width()
                - gutters[0]
                - gutters[1]
                - if horizontal {
                    0.0
                } else {
                    self.minimum_body.0 + self.gap
                },
            cell.height()
                - gutters[2]
                - gutters[3]
                - if horizontal {
                    self.minimum_body.1 + self.gap
                } else {
                    0.0
                },
        )
    }

    pub(crate) fn assign_fit(
        &self,
        cell: PixelRect,
        guide: Option<(f64, f64)>,
        gutters: [f64; 4],
        scope: &FitScope,
    ) -> Result<crate::layout::fit::FitOutcome<PixelRect>, Error> {
        let mut insets = [0.0; 4];
        if let Some((width, height)) = guide {
            match self.edge {
                LegendPosition::OutsideLeftTop
                | LegendPosition::OutsideLeft
                | LegendPosition::OutsideLeftBottom => insets[0] = width + self.gap,
                LegendPosition::OutsideRightTop
                | LegendPosition::OutsideRight
                | LegendPosition::OutsideRightBottom => insets[1] = width + self.gap,
                LegendPosition::OutsideBottomLeft
                | LegendPosition::OutsideBottom
                | LegendPosition::OutsideBottomRight => insets[2] = height + self.gap,
                LegendPosition::OutsideTopLeft
                | LegendPosition::OutsideTop
                | LegendPosition::OutsideTopRight => insets[3] = height + self.gap,
                _ => {}
            }
        }
        FrameRequirements {
            minimum_body: self.minimum_body,
            natural_insets: insets,
        }
        .assign_fit(cell, gutters, scope)
    }

    pub(crate) fn place(&self, residual: PixelRect, guide: (f64, f64)) -> PixelRect {
        let (width, height) = guide;
        let align = match self.edge {
            LegendPosition::OutsideRightTop
            | LegendPosition::OutsideLeftTop
            | LegendPosition::OutsideTopRight
            | LegendPosition::OutsideBottomRight => 1.0,
            LegendPosition::OutsideRightBottom
            | LegendPosition::OutsideLeftBottom
            | LegendPosition::OutsideTopLeft
            | LegendPosition::OutsideBottomLeft => 0.0,
            _ => 0.5,
        };
        let (left, bottom) = match self.edge {
            LegendPosition::OutsideRightTop
            | LegendPosition::OutsideRight
            | LegendPosition::OutsideRightBottom => (
                residual.x1 + self.gap,
                residual.y0 + (residual.height() - height).max(0.0) * align,
            ),
            LegendPosition::OutsideLeftTop
            | LegendPosition::OutsideLeft
            | LegendPosition::OutsideLeftBottom => (
                residual.x0 - self.gap - width,
                residual.y0 + (residual.height() - height).max(0.0) * align,
            ),
            LegendPosition::OutsideTopLeft
            | LegendPosition::OutsideTop
            | LegendPosition::OutsideTopRight => (
                residual.x0 + (residual.width() - width).max(0.0) * align,
                residual.y1 + self.gap,
            ),
            LegendPosition::OutsideBottomLeft
            | LegendPosition::OutsideBottom
            | LegendPosition::OutsideBottomRight => (
                residual.x0 + (residual.width() - width).max(0.0) * align,
                residual.y0 - self.gap - height,
            ),
            _ => unreachable!("inside guides are collision overlays, not outside tracks"),
        };
        PixelRect::new(left, left + width, bottom, bottom + height)
    }
}

impl ResolvedLegend {
    pub(crate) fn observe_feedback(
        &self,
        round: &mut FeedbackRound,
        available_width: i64,
    ) -> Result<(), Error> {
        round.observe_box(PixelRect::new(
            self.bounds.left,
            self.bounds.right,
            self.bounds.bottom,
            self.bounds.top,
        ))?;
        let (x, y) = self.bounds.anchor();
        round.observe_number(x)?;
        round.observe_number(y)?;
        self.legend.observe_feedback(round, available_width)
    }
}

pub(crate) struct MeasuredPlotRail {
    pub(crate) track: PixelRect,
    pub(crate) owner: crate::layout::PanelPath,
    /// External axes are selected by the enclosing Canvas after all suppliers
    /// have measured. Their plans belong to the trial, not this cached child.
    /// A Table can also defer selection in a rejected trial with an outstanding
    /// gutter or height request. Only external axes can be absent at replay.
    panel: Option<crate::canvas::plot_rail::PlotRailPlan>,
}

impl MeasuredPlotRail {
    pub(crate) fn panel<'a>(
        &'a self,
        borrowed: &mut std::slice::Iter<'a, crate::canvas::plot_rail::PlotRailPlan>,
    ) -> Result<&'a crate::canvas::plot_rail::PlotRailPlan, Error> {
        self.panel
            .as_ref()
            .or_else(|| borrowed.next())
            .ok_or_else(|| Error::Render("missing resolved borrowed Plot rail".into()))
    }
}

pub(crate) struct MeasuredPlotPlan {
    pub(crate) plot_id: crate::orchestrator::registration::PlotOccurrenceId,
    pub(crate) panel_path: crate::layout::PanelPath,
    pub(crate) selected: crate::orchestrator::assignment::PlotMeasureAssignment,
    pub(crate) preference:
        Option<std::sync::Arc<crate::orchestrator::assignment::PlotFrameHeightPreference>>,
    pub(crate) panel_box: PixelRect,
    pub(crate) minimum_body: (f64, f64),
    pub(crate) result: PlotRenderResult,
    pub(crate) legend: Option<ResolvedLegend>,
    pub(crate) layers: Option<PlotLayerNames>,
    pub(crate) rails: Vec<MeasuredPlotRail>,
    pub(crate) surface: crate::Color,
}

pub(crate) struct PlotLayerNames {
    pub(crate) grid: String,
    pub(crate) axes: String,
}

impl PlotLayerNames {
    fn prepare(context: &PlotMeasureContext<'_, '_>) -> Result<Self, Error> {
        let render = crate::orchestrator::registration::render_name(Some(context.registered));
        if context.canvas.is_some() || (!context.registered.source.has_facets() && render.is_some())
        {
            let scope = render.expect("configured plot render scope");
            let mut layers = [String::new(), String::new()];
            for (layer, suffix) in layers.iter_mut().zip(["grid", "axes"]) {
                let length = scope
                    .len()
                    .checked_add(suffix.len() + 1)
                    .ok_or_else(|| Error::Render("plot layer name length overflow".into()))?;
                crate::data::source::reserve_source_string(layer, length)?;
                layer.push_str(scope);
                layer.push('-');
                layer.push_str(suffix);
            }
            let [grid, axes] = layers;
            Ok(Self { grid, axes })
        } else if context.registered.source.has_facets() {
            let scope = crate::orchestrator::registration::render_name(Some(context.registered))
                .expect("facet plot scope");
            let mut layers = [String::new(), String::new()];
            for (layer, suffix) in layers.iter_mut().zip(["grid", "axes"]) {
                let length = scope
                    .len()
                    .checked_add(suffix.len() + 1)
                    .ok_or_else(|| Error::Render("facet layer length overflow".into()))?;
                crate::data::source::reserve_source_string(layer, length)?;
                layer.push_str(scope);
                layer.push('-');
                layer.push_str(suffix);
            }
            let [grid, axes] = layers;
            Ok(Self { grid, axes })
        } else {
            Ok(Self {
                grid: "grid".to_owned(),
                axes: "axes".to_owned(),
            })
        }
    }
}

pub(crate) fn place_outside_legend(
    legend: Legend,
    position: LegendPosition,
    cell: PixelRect,
    minimum_body: (f64, f64),
    scope: &FitScope,
) -> Result<crate::layout::fit::FitOutcome<(PixelRect, ResolvedLegend)>, Error> {
    let frame = AssignedGuideFrame::new(position, minimum_body, legend.metrics.outside_gap);
    let panel_box = match frame.assign_fit(
        cell,
        Some((legend.allocation_width(), legend.allocation_height())),
        [0.0; 4],
        scope,
    )? {
        crate::layout::fit::FitOutcome::Measured(panel) => panel,
        crate::layout::fit::FitOutcome::Miss(reason) => {
            return Ok(crate::layout::fit::FitOutcome::Miss(reason))
        }
    };
    let bounds = resolve_box(
        &legend,
        &frame,
        position,
        LegendDefault::LowestOverlap,
        panel_box,
        panel_box,
        &[],
    )?;
    Ok(crate::layout::fit::FitOutcome::Measured((
        panel_box,
        ResolvedLegend { legend, bounds },
    )))
}

pub(crate) const fn is_outside(position: LegendPosition) -> bool {
    matches!(
        position,
        LegendPosition::OutsideRightTop
            | LegendPosition::OutsideRight
            | LegendPosition::OutsideRightBottom
            | LegendPosition::OutsideLeftTop
            | LegendPosition::OutsideLeft
            | LegendPosition::OutsideLeftBottom
            | LegendPosition::OutsideTopLeft
            | LegendPosition::OutsideTop
            | LegendPosition::OutsideTopRight
            | LegendPosition::OutsideBottomLeft
            | LegendPosition::OutsideBottom
            | LegendPosition::OutsideBottomRight
    )
}

const fn is_inside(position: LegendPosition) -> bool {
    !is_outside(position)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OutsideGuideViewKey {
    round: usize,
    ordinal: u32,
    descriptor: usize,
    edge: usize,
    compact: bool,
    compact_changes: bool,
    outer: [u64; 4],
    content_height: bool,
    minimum: [u64; 2],
    assigned_gutters: [u64; 4],
}

#[derive(Debug)]
enum CachedOutsideGuideOutcome {
    Measured(Legend),
    Miss(FitFailure),
}

#[derive(Debug)]
struct CachedOutsideGuide {
    outcome: CachedOutsideGuideOutcome,
    compact_changes: bool,
}

impl CachedOutsideGuide {
    fn copy(&self) -> Result<(crate::layout::fit::FitOutcome<Legend>, bool), Error> {
        let outcome = match &self.outcome {
            CachedOutsideGuideOutcome::Measured(guide) => {
                crate::layout::fit::FitOutcome::Measured(guide.clone())
            }
            CachedOutsideGuideOutcome::Miss(failure) => {
                let mut message = String::new();
                crate::data::source::reserve_source_string(&mut message, failure.message.len())?;
                message.push_str(&failure.message);
                crate::layout::fit::FitOutcome::Miss(FitFailure {
                    reason: failure.reason.clone(),
                    message,
                })
            }
        };
        Ok((outcome, self.compact_changes))
    }
}

#[derive(Debug, Default)]
pub(crate) struct OutsideGuideCache {
    entries: std::sync::Mutex<Vec<(OutsideGuideViewKey, std::sync::Arc<CachedOutsideGuide>)>>,
}

impl OutsideGuideCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn resolve(
        &self,
        key: OutsideGuideViewKey,
        build: impl FnOnce() -> Result<CachedOutsideGuide, Error>,
    ) -> Result<std::sync::Arc<CachedOutsideGuide>, Error> {
        crate::operation::check()?;
        {
            let entries = self.entries.lock().map_err(|_| {
                Error::Render("outside guide view cache synchronization failed".into())
            })?;
            if let Some((_, cached)) = entries.iter().find(|(cached, _)| *cached == key) {
                return Ok(std::sync::Arc::clone(cached));
            }
        }
        let outcome = build()?;
        crate::operation::check()?;
        let stored = crate::data::source::source_arc(outcome)?;
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| Error::Render("outside guide view cache synchronization failed".into()))?;
        if let Some((_, cached)) = entries.iter().find(|(cached, _)| *cached == key) {
            return Ok(std::sync::Arc::clone(cached));
        }
        entries.retain(|(cached, _)| cached.round == key.round);
        entries.try_reserve(1).map_err(|error| {
            Error::Render(format!("outside guide view cache reservation failed: {error}").into())
        })?;
        entries.push((key, std::sync::Arc::clone(&stored)));
        Ok(stored)
    }
}

fn plot_assigned_gutters(round: &FeedbackRound, address: &ComponentAddress) -> [f64; 4] {
    crate::orchestrator::assignment::ParentInsets::consumed(round, address).assigned_gutters()
}

#[expect(
    clippy::too_many_arguments,
    reason = "one cached outside-guide view keeps the selected owner, attempt view, constraints and round explicit"
)]
fn prepare_plot_outside_guide(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    owner: &ComponentAddress,
    descriptor: &std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>,
    outer: PixelRect,
    minimum: (f64, f64),
    content_height: bool,
    edge: LegendPosition,
    compact: bool,
    compact_changes: &mut bool,
    ordinal: u32,
    round: &FeedbackRound,
) -> Result<crate::layout::fit::FitOutcome<Legend>, Error> {
    use crate::layout::fit::FitOutcome;
    let address = &factory.registered.scope.address;
    let assigned_gutters = plot_assigned_gutters(round, address);
    let key = OutsideGuideViewKey {
        round: round.ordinal(),
        ordinal,
        descriptor: std::sync::Arc::as_ptr(descriptor) as usize,
        edge: edge as usize,
        compact,
        compact_changes: *compact_changes,
        outer: [
            outer.x0.to_bits(),
            outer.x1.to_bits(),
            outer.y0.to_bits(),
            outer.y1.to_bits(),
        ],
        content_height,
        minimum: [minimum.0.to_bits(), minimum.1.to_bits()],
        assigned_gutters: assigned_gutters.map(f64::to_bits),
    };
    let input_compact_changes = *compact_changes;
    let cached = factory.intrinsic.outside_guide_cache().resolve(key, || {
        let request =
            crate::text::TextRequestContext::new(&factory.registered.appearance, factory.text);
        let gap = Legend::outside_gap(descriptor, &request)?;
        let frame = AssignedGuideFrame::new(edge, minimum, gap);
        let available = frame.available(outer, assigned_gutters);
        let mut next_compact_changes = input_compact_changes;
        let guide_scope = FitScope::new(owner, ordinal);
        #[cfg(test)]
        OUTER_GUIDE_MEASUREMENTS.with(|calls| calls.set(calls.get() + 1));
        let outcome = Legend::measure_assigned(
            std::sync::Arc::clone(descriptor),
            (available.0, (!content_height).then_some(available.1)),
            GuidePlacement::Outside {
                horizontal: frame.horizontal(),
            },
            compact,
            &request,
            &mut next_compact_changes,
            &guide_scope,
        )?;
        let outcome = match outcome {
            FitOutcome::Measured(guide) => CachedOutsideGuideOutcome::Measured(guide),
            FitOutcome::Miss(failure) => CachedOutsideGuideOutcome::Miss(failure),
        };
        Ok(CachedOutsideGuide {
            outcome,
            compact_changes: next_compact_changes,
        })
    })?;
    let (outcome, next_compact_changes) = cached.copy()?;
    *compact_changes = next_compact_changes;
    Ok(outcome)
}

#[expect(
    clippy::too_many_arguments,
    reason = "preview evaluates the same outside-guide candidates as plan_plot before shared tick spans"
)]
pub(crate) fn preview_outside_guide_panel(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    owner: &ComponentAddress,
    descriptor: &std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>,
    outer: PixelRect,
    minimum: (f64, f64),
    content_height: bool,
    position: LegendPosition,
    round: &FeedbackRound,
) -> Result<Option<PixelRect>, Error> {
    use crate::layout::fit::FitOutcome;
    let address = &factory.registered.scope.address;
    let assigned_gutters = plot_assigned_gutters(round, address);
    let automatic_edges = [
        LegendPosition::OutsideRight,
        LegendPosition::OutsideTop,
        LegendPosition::OutsideBottom,
        LegendPosition::OutsideLeft,
    ];
    let edges: &[LegendPosition] = if position == LegendPosition::Auto {
        &automatic_edges
    } else {
        std::slice::from_ref(&position)
    };
    for (edge_index, &edge) in edges.iter().enumerate() {
        let mut compact_changes = true;
        for compact in [false, true] {
            if compact && !compact_changes {
                continue;
            }
            let ordinal = u32::try_from(edge_index * 2 + usize::from(compact))
                .map_err(|_| Error::Render("guide attempt ordinal overflowed".into()))?;
            let outcome = prepare_plot_outside_guide(
                factory,
                owner,
                descriptor,
                outer,
                minimum,
                content_height,
                edge,
                compact,
                &mut compact_changes,
                ordinal,
                round,
            )?;
            let guide = match outcome {
                FitOutcome::Measured(guide) => guide,
                FitOutcome::Miss(_) => continue,
            };
            let frame = AssignedGuideFrame::new(edge, minimum, guide.metrics.outside_gap);
            let scope = FitScope::new(address, ordinal);
            match frame.assign_fit(
                outer,
                Some((guide.allocation_width(), guide.allocation_height())),
                assigned_gutters,
                &scope,
            )? {
                FitOutcome::Measured(panel) => return Ok(Some(panel)),
                FitOutcome::Miss(_) => {}
            }
        }
    }
    Ok(None)
}

pub(crate) fn prepare_plot_rail_layout(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    outer: PixelRect,
    ranges: Option<[(f64, f64); 2]>,
    round: &FeedbackRound,
) -> Result<
    crate::layout::fit::FitOutcome<std::sync::Arc<crate::layout::rail::PlotRailLayout>>,
    Error,
> {
    use crate::layout::fit::FitOutcome;
    let rails = factory
        .intrinsic
        .rail_set()
        .filter(|rails| !rails.rails.is_empty());
    let address = &factory.registered.scope.address;
    let gutters = plot_assigned_gutters(round, address);
    let key = crate::layout::rail::PlotRailLayoutKey::new(round.ordinal(), outer, ranges, gutters);
    let cached = factory.intrinsic.rail_layout_cache().resolve(key, || {
        let request =
            crate::text::TextRequestContext::new(&factory.registered.appearance, factory.text);
        let minimum = crate::layout::interior::intrinsic_body_minimum_for_ranges(
            factory.registered,
            factory.intrinsic,
            factory.operation,
            &request,
            ranges,
        )?;
        let split = if let Some(rails) = rails {
            let minimum_for_rails = (
                minimum.0 + gutters[0] + gutters[1],
                minimum.1 + gutters[2] + gutters[3],
            );
            match crate::layout::rail::allocate_tracks(
                outer,
                rails,
                minimum_for_rails,
                &request,
                address,
                round,
            )? {
                FitOutcome::Measured(split) => Some(split),
                FitOutcome::Miss(failure) => {
                    return Ok(crate::layout::rail::CachedPlotRailLayout::Miss(failure));
                }
            }
        } else {
            None
        };
        Ok(crate::layout::rail::CachedPlotRailLayout::Measured(
            std::sync::Arc::new(crate::layout::rail::PlotRailLayout { minimum, split }),
        ))
    })?;
    Ok(match cached.as_ref() {
        crate::layout::rail::CachedPlotRailLayout::Measured(layout) => {
            FitOutcome::Measured(std::sync::Arc::clone(layout))
        }
        crate::layout::rail::CachedPlotRailLayout::Miss(failure) => {
            FitOutcome::Miss(failure.clone())
        }
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "the two-pass panel lifecycle keeps discovery, reservation, collision resolution, and frozen output together"
)]
pub(crate) fn plan_plot(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    mut entry: PlotMeasureAssignment,
    role: LegendRole,
    guides: GuideConsumption<'_>,
    fit_scope: &FitScope,
    round: &mut FeedbackRound,
) -> Result<crate::layout::fit::FitOutcome<std::sync::Arc<MeasuredPlotPlan>>, Error> {
    use crate::layout::fit::FitOutcome;
    use crate::layout::kernel::TrialOutcome;
    let plot = factory.registered.source;
    let kind = plot.kind();
    let address = &factory.registered.scope.address;
    let request =
        crate::text::TextRequestContext::new(&factory.registered.appearance, factory.text);
    let discrete_guide = guides.local_guide;

    // Native tracks place their own descriptor. Transporting it does not
    // create a second, outer guide on a Canvas mount.
    let discrete_guide = if kind.has_colorbar_track() || kind == PlotKind::Matrix {
        None
    } else {
        discrete_guide
    };
    let rail_layout = match prepare_plot_rail_layout(factory, entry.frame, entry.ranges(), round)? {
        FitOutcome::Measured(layout) => layout,
        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
    };
    let minimum = rail_layout.minimum;
    let rail_split: Option<&crate::layout::rail::RailSplit> = rail_layout.split.as_ref();
    if let Some(split) = rail_split {
        entry.frame = split.content;
        entry.body = split.content;
        entry.axis_label_width = split.content.width();
    }
    let position = plot.legend_position_spec();
    let bypass_outside_guide = role == LegendRole::Suppressed
        || discrete_guide.is_none()
        || crate::orchestrator::registration::legend_policy(plot, Some(factory.registered))
            == LegendPolicy::Hidden
        || (position != LegendPosition::Auto && !is_outside(position));
    if entry.content_height
        && !kind.has_colorbar_track()
        && (!entry.fill_content_height || bypass_outside_guide)
    {
        let (frame, preferred) = content_frame(factory, &entry, &request, round, address, None)?;
        entry = factory.apply_change(
            entry,
            PlotAssignmentChange::ContentPreference { frame, preferred },
        )?;
    }
    if let FitOutcome::Miss(failure) = (FrameRequirements {
        minimum_body: minimum,
        natural_insets: [0.0; 4],
    })
    .assign_fit(entry.frame, [0.0; 4], &FitScope::new(address, 0))?
    {
        return Ok(FitOutcome::Miss(failure));
    }
    if bypass_outside_guide {
        return plan_plot_attempt(
            factory,
            &entry,
            role,
            GuideTrialChoice {
                edge: position,
                compact: false,
            },
            guides,
            discrete_guide,
            fit_scope,
            round,
            address,
            None,
            None,
            minimum,
            entry.frame,
            entry.content_preference,
            rail_split,
        );
    }
    let initial_scope = FitScope::new(address, 0);
    let (discovery_assignment, discovered, discovery) =
        match measure_geometry(factory, entry.clone(), role, guides, &initial_scope)? {
            FitOutcome::Measured(value) => value,
            FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
        };
    if discovered.decoration_mode == crate::spec::DecorationMode::SelfManaged {
        if entry.content_height && entry.fill_content_height {
            let (_, preference) = content_frame(factory, &entry, &request, round, address, None)?;
            entry.content_preference = Some(preference);
        }
        return plan_plot_attempt(
            factory,
            &entry,
            role,
            GuideTrialChoice {
                edge: position,
                compact: false,
            },
            guides,
            discrete_guide,
            fit_scope,
            round,
            address,
            None,
            Some((discovery_assignment, discovered, discovery)),
            minimum,
            entry.frame,
            entry.content_preference,
            rail_split,
        );
    }
    let automatic_edges = [
        LegendPosition::OutsideRight,
        LegendPosition::OutsideTop,
        LegendPosition::OutsideBottom,
        LegendPosition::OutsideLeft,
    ];
    let edges: &[LegendPosition] = if position == LegendPosition::Auto {
        &automatic_edges
    } else {
        std::slice::from_ref(&position)
    };
    let mut first_miss = None;
    for (edge_index, &edge) in edges.iter().enumerate() {
        let horizontal = matches!(
            edge,
            LegendPosition::OutsideTopLeft
                | LegendPosition::OutsideTop
                | LegendPosition::OutsideTopRight
                | LegendPosition::OutsideBottomLeft
                | LegendPosition::OutsideBottom
                | LegendPosition::OutsideBottomRight
        );
        let mut compact_changes = true;
        for compact in [false, true] {
            if compact && !compact_changes {
                continue;
            }
            round.claim_guide_trial(
                address,
                if position == LegendPosition::Auto {
                    8
                } else {
                    2
                },
                u32::try_from(edge_index * 2 + usize::from(compact))
                    .map_err(|_| Error::Render("guide attempt ordinal overflowed".into()))?,
            )?;
            let ordinal = u32::try_from(edge_index * 2 + usize::from(compact))
                .map_err(|_| Error::Render("guide attempt ordinal overflowed".into()))?;
            let scope = FitScope::new(address, ordinal);
            let assigned_gutters = plot_assigned_gutters(round, address);
            let guide_slot = discrete_guide.expect("contributing panel guide");
            let guide = match prepare_plot_outside_guide(
                factory,
                &guide_slot.owner,
                &guide_slot.descriptor,
                entry.frame,
                minimum,
                entry.content_height,
                edge,
                compact,
                &mut compact_changes,
                ordinal,
                round,
            )? {
                FitOutcome::Measured(guide) => guide,
                FitOutcome::Miss(reason) => {
                    FitFailure::retain_least(&mut first_miss, reason);
                    continue;
                }
            };
            let size = (guide.allocation_width(), guide.allocation_height());
            let gap = guide.metrics.outside_gap;
            let frame = AssignedGuideFrame::new(edge, minimum, gap);
            let trial_frame = if entry.content_height {
                let (panel, preference) = content_frame(
                    factory,
                    &entry,
                    &request,
                    round,
                    address,
                    Some((horizontal, size, gap)),
                )?;
                (panel, Some(preference))
            } else {
                (entry.frame, entry.content_preference)
            };
            let panel =
                match frame.assign_fit(trial_frame.0, Some(size), assigned_gutters, &scope)? {
                    FitOutcome::Measured(panel) => panel,
                    FitOutcome::Miss(reason) => {
                        FitFailure::retain_least(&mut first_miss, reason);
                        continue;
                    }
                };
            if let FitOutcome::Miss(reason) = check_assigned_body(
                &factory.context(&entry, guides, fit_scope)?,
                &discovered,
                entry.frame,
                panel,
                &request,
                &scope,
            )? {
                FitFailure::retain_least(&mut first_miss, reason);
                continue;
            }
            let checkpoint = round.begin_trial()?;
            round.observe_count(edge as usize)?;
            round.observe_count(usize::from(compact))?;

            let outcome = plan_plot_attempt(
                factory,
                &entry,
                role,
                GuideTrialChoice { edge, compact },
                guides,
                discrete_guide,
                fit_scope,
                round,
                address,
                Some(guide),
                None,
                minimum,
                trial_frame.0,
                trial_frame.1,
                rail_split,
            )?;
            let plan = match outcome {
                FitOutcome::Measured(plan) => plan,
                FitOutcome::Miss(failure) => {
                    round.record_failure(failure)?;
                    if let TrialOutcome::Miss(failure) = round.finish_trial(checkpoint) {
                        FitFailure::retain_least(&mut first_miss, failure);
                    }
                    continue;
                }
            };
            match round.finish_trial(checkpoint) {
                _outcome @ (TrialOutcome::Fit | TrialOutcome::Provisional) => {
                    return Ok(FitOutcome::Measured(plan));
                }
                TrialOutcome::Miss(reason) => {
                    FitFailure::retain_least(&mut first_miss, reason);
                }
            }
        }
    }
    Ok(FitOutcome::Miss(first_miss.unwrap_or_else(|| {
        FitScope::new(address, 0).failure(
            FitKind::LegendOrGuide,
            "outside guide policy found no fitting containing frame",
        )
    })))
}

fn content_frame(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    entry: &PlotMeasureAssignment,
    request: &crate::text::TextRequestContext<'_, '_>,
    round: &FeedbackRound,
    address: &ComponentAddress,
    guide: Option<(bool, (f64, f64), f64)>,
) -> Result<(PixelRect, f64), Error> {
    let plot = factory.registered.source;
    let ranges = factory.content_ranges(entry, round);
    let insets =
        crate::orchestrator::assignment::ParentInsets::consumed(round, address).assigned_gutters();
    let hard = crate::layout::interior::intrinsic_body_minimum_for_ranges(
        factory.registered,
        factory.intrinsic,
        factory.operation,
        request,
        ranges,
    )?;
    let preference = crate::layout::interior::sizing::body_preference(
        plot,
        Some(factory.registered),
        factory.intrinsic,
        factory.operation,
        request,
        hard,
    )?;
    let mut width = entry.frame.width() - insets[0] - insets[1];
    if let Some((false, (guide_width, _), gap)) = guide {
        width -= guide_width + gap;
    }
    if width < hard.0 {
        return Err(Error::Render(
            "content frame cannot preserve the scientific body width".into(),
        ));
    }
    let mut height = plot.natural_body_height(
        Some(factory.registered),
        factory.intrinsic,
        factory.operation,
        request,
        width,
        preference.1,
        ranges,
    )?;
    if let Some((horizontal, (_, guide_height), gap)) = guide {
        height = if horizontal {
            height + guide_height + gap
        } else {
            height.max(guide_height)
        };
    }
    height += insets[2] + insets[3];
    let assigned = if entry.fill_content_height {
        height.max(entry.frame.height())
    } else {
        height
    };
    Ok((
        PixelRect::new(
            entry.frame.x0,
            entry.frame.x1,
            entry.frame.y0,
            entry.frame.y0 + assigned,
        ),
        height,
    ))
}

#[allow(
    clippy::too_many_lines,
    reason = "one body owner evaluates all assigned fit predicates"
)]
pub(crate) fn check_assigned_body(
    context: &PlotMeasureContext<'_, '_>,
    discovered: &PlotRenderResult,
    cell: PixelRect,
    assigned: PixelRect,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> Result<crate::layout::fit::FitOutcome<()>, Error> {
    use crate::layout::fit::{self, FitOutcome};
    use crate::orchestrator::assignment::{AxisDomainAssignments, AxisPairScope};
    let pair = match context.assignment.local.domains {
        AxisDomainAssignments::Pair(_) => AxisPairScope::Pair,
        AxisDomainAssignments::Marginal { .. } => AxisPairScope::MarginalCentral,
        AxisDomainAssignments::Matrix { .. } => {
            // The probe has no outer axes. Check the occupied track minima;
            // the complete trial selects and measures each cell's ticks.
            let minimum = crate::plots::matrix::intrinsic_body_minimum(
                context.registered.source,
                Some(context.registered),
                context.operation,
                theme,
            )?;
            let frame = FrameRequirements {
                minimum_body: minimum,
                natural_insets: [0.; 4],
            };
            return Ok(match frame.assign_fit(assigned, [0.; 4], scope)? {
                FitOutcome::Measured(_) => FitOutcome::Measured(()),
                FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            });
        }
    };
    let old = discovered.layout.projection.panel_box();
    let width = assigned.width() - (cell.width() - old.width());
    let height = assigned.height() - (cell.height() - old.height());
    if !width.is_finite() || !height.is_finite() {
        return Err(Error::Render(
            "assigned body extent arithmetic is not finite".into(),
        ));
    }
    if width <= 0.0 || height <= 0.0 {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            "guide leaves no assigned data panel",
        )));
    }
    let mut miss = None;

    let mut layout = discovered.layout.clone();
    layout.projection = crate::layout::Projection::new(
        layout.projection.x_range(),
        layout.projection.y_range(),
        (old.x0, old.x0 + width, old.y0, old.y0 + height),
    )
    .with_categories(layout.projection.category_counts())
    .with_transforms_from(&layout.projection);
    // This partial check covers indivisible sources and titles only. Automatic
    // numeric sources are regenerated by the complete frame trial below.
    if discovered.x_domain == crate::spec::AxisDomain::Continuous && !layout.x_axis.explicit_ticks {
        layout.x_axis.ticks.clear();
    }
    if discovered.y_domain == crate::spec::AxisDomain::Continuous && !layout.y_axis.explicit_ticks {
        layout.y_axis.ticks.clear();
    }
    if discovered.decoration_mode == crate::spec::DecorationMode::Standard {
        if let FitOutcome::Miss(reason) =
            fit::outcome(layout.measure_axes(theme, scope, context.semantic_inputs(pair)?))?
        {
            FitFailure::retain_least(&mut miss, reason);
        }
    }
    // The discovery pass already resolved typed anchors on its actual axes.
    let annotations = &discovered.panel_text;
    for (index, annotation) in annotations.iter().enumerate() {
        if annotation.text_plan.width() + 16.0 > width
            || annotation.text_plan.height() + 16.0 > height
        {
            FitFailure::retain_least(
                &mut miss,
                scope.child(AddressRole::Annotation, index)?.failure(
                    FitKind::Text,
                    "panel annotation does not fit the assigned body after guide reservation",
                ),
            );
        }
    }

    let panel = PixelRect::new(
        assigned.x0 + old.x0 - cell.x0,
        assigned.x0 + old.x0 - cell.x0 + width,
        assigned.y0 + old.y0 - cell.y0,
        assigned.y0 + old.y0 - cell.y0 + height,
    );
    for (index, annotation) in annotations.iter().enumerate() {
        let a = annotation.bounds_in(panel);
        for other in &annotations[index + 1..] {
            let b = other.bounds_in(panel);
            if a.x0 < b.x1 && a.x1 > b.x0 && a.y0 < b.y1 && a.y1 > b.y0 {
                FitFailure::retain_least(
                    &mut miss,
                    scope.child(AddressRole::Annotation, index)?.failure(
                        FitKind::OverlayCollision,
                        "panel annotations collide in the assigned containing frame",
                    ),
                );
            }
        }
    }
    Ok(match miss {
        Some(failure) => FitOutcome::Miss(failure),
        None => FitOutcome::Measured(()),
    })
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::similar_names,
    reason = "one immutable frame attempt owns discovery, feedback and retained geometry"
)]
fn plan_plot_attempt(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    entry: &PlotMeasureAssignment,
    role: LegendRole,
    choice: GuideTrialChoice,
    guides: GuideConsumption<'_>,
    discrete_guide: Option<&GuideSlot>,
    _fit_scope: &FitScope,
    round: &mut FeedbackRound,
    address: &ComponentAddress,
    assigned_guide: Option<Legend>,
    initial: Option<(PlotMeasureAssignment, PlotRenderResult, GeometrySnapshot)>,
    minimum: (f64, f64),
    frame_box: PixelRect,
    content_preference: Option<f64>,
    rail_split: Option<&crate::layout::rail::RailSplit>,
) -> Result<crate::layout::fit::FitOutcome<std::sync::Arc<MeasuredPlotPlan>>, Error> {
    use crate::layout::fit::FitOutcome;
    let scope = FitScope::new(address, round.attempt_ordinal(address));
    let plot = factory.registered.source;
    let kind = plot.kind();
    let request =
        crate::text::TextRequestContext::new(&factory.registered.appearance, factory.text);
    let cell = frame_box;
    round.begin_owner(address)?;
    round.observe_box(cell)?;
    let registered = factory.registered;
    let legend_default = kind.legend_default(registered.raw_windows()[1].is_some());

    let branch = factory.fork(entry, choice, round)?;
    let crate::orchestrator::assignment::PlotMeasureBranch {
        root,
        entry: mut selected,
    } = branch;
    let factory = factory.for_branch(&root)?;
    let position = selected.guide.edge;
    if let Some(preferred) = content_preference {
        selected = factory.apply_change(
            selected,
            PlotAssignmentChange::ContentPreference {
                frame: frame_box,
                preferred,
            },
        )?;
    }
    let domain_target = |axis| {
        let side = match axis {
            ClearanceAxis::X => 0,
            ClearanceAxis::Y => 1,
        };
        registered.policy.linked_axes[side]
            .as_ref()
            .map_or(address, |link| &link.owner)
    };
    // Logarithmic forest layouts already project exponents on a linear
    // axis. The shared domain feedback contract always uses raw values.
    let submit_expansion = |expansion: DomainExpansion, round: &mut FeedbackRound| {
        let axis = expansion.axis;
        let mut feedback = expansion;
        if axis == ClearanceAxis::X && registered.axes.logarithmic() {
            let log = crate::coordinates::AxisScale::Log10;
            feedback.limits = (
                log.inverse(expansion.limits.0)?,
                log.inverse(expansion.limits.1)?,
            );
        }
        feedback.submit(round, address, domain_target(axis))
    };
    let planned_x_limits = round
        .feedback_domain(
            domain_target(ClearanceAxis::X),
            FeedbackKind::AutomaticDomainX,
        )
        .map(|range| {
            plot.x_axis_spec()
                .window
                .map(crate::layout::RawWindow::pair)
                .map_or(range, |base| (base.0.min(range.0), base.1.max(range.1)))
        });
    let planned_y_limits = round
        .feedback_domain(
            domain_target(ClearanceAxis::Y),
            FeedbackKind::AutomaticDomainY,
        )
        .map(|range| {
            plot.y_axis_spec()
                .window
                .map(crate::layout::RawWindow::pair)
                .map_or(range, |base| (base.0.min(range.0), base.1.max(range.1)))
        });
    let discovery_panel = if let Some(guide) = &assigned_guide {
        let gutters = crate::orchestrator::assignment::ParentInsets::consumed(round, address)
            .assigned_gutters();
        let frame = AssignedGuideFrame::new(position, minimum, guide.metrics.outside_gap);
        match frame.assign_fit(
            cell,
            Some((guide.allocation_width(), guide.allocation_height())),
            gutters,
            &scope,
        )? {
            FitOutcome::Measured(panel) => panel,
            FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
        }
    } else {
        cell
    };
    // An empty guide can reuse discovery only at the consumed domain. Free
    // facets otherwise keep replaying the pre-feedback provisional payload.
    let initial = initial.filter(|(_, result, _)| {
        (result.x_domain == crate::spec::AxisDomain::Categorical
            || planned_x_limits.is_none_or(|range| range == result.layout.projection.x_range()))
            && (result.y_domain == crate::spec::AxisDomain::Categorical
                || planned_y_limits.is_none_or(|range| range == result.layout.projection.y_range()))
    });
    let (discovered, discovery) = if let Some((allocation, result, geometry)) = initial {
        selected = factory.apply_change(
            selected,
            PlotAssignmentChange::NumericExplanation {
                body: allocation.body,
            },
        )?;
        (result, geometry)
    } else {
        let width = if assigned_guide.is_some() {
            let gutters = crate::orchestrator::assignment::ParentInsets::consumed(round, address)
                .assigned_gutters();
            (discovery_panel.width() + gutters[0] + gutters[1] - minimum.0).max(0.0)
        } else {
            selected.axis_label_width
        };
        selected = factory.apply_change(
            selected,
            match assigned_guide.as_ref() {
                Some(guide) if is_outside(position) => PlotAssignmentChange::OutsideGuide {
                    body: discovery_panel,
                    axis_label_width: width,
                    allocation: GuideAllocation::Width(guide.available_width()),
                },
                _ => PlotAssignmentChange::AxisInsets {
                    body: discovery_panel,
                    axis_label_width: width,
                },
            },
        )?;
        match measure_geometry(&factory, selected, role, guides, &scope)? {
            FitOutcome::Measured((allocation, result, geometry)) => {
                selected = allocation;
                (result, geometry)
            }
            FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
        }
    };
    let visible = discovered.decoration_mode != crate::spec::DecorationMode::SelfManaged
        && role == LegendRole::Panel
        && crate::orchestrator::registration::legend_policy(plot, Some(factory.registered))
            != LegendPolicy::Hidden
        && discrete_guide.is_some();
    let legend = if let Some(guide) = assigned_guide {
        Some(guide)
    } else if visible {
        let guide_scope = FitScope::new(
            &discrete_guide.expect("visible panel guide").owner,
            scope.ordinal,
        );
        #[cfg(test)]
        OUTER_GUIDE_MEASUREMENTS.with(|calls| calls.set(calls.get() + 1));
        let panel = discovered.layout.projection.panel_box();
        match Legend::measure_assigned(
            std::sync::Arc::clone(&discrete_guide.expect("visible panel guide").descriptor),
            (panel.width(), panel.height()),
            GuidePlacement::Inside,
            selected.guide.compact,
            &request,
            &mut false,
            &guide_scope,
        )? {
            FitOutcome::Measured(guide) => Some(guide),
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        }
    } else {
        None
    };
    let frame = AssignedGuideFrame::new(
        position,
        minimum,
        legend
            .as_ref()
            .map_or(0.0, |guide| guide.metrics.outside_gap),
    );
    let insets = crate::orchestrator::assignment::ParentInsets::consumed(round, address);
    let assigned_gutters = insets.assigned_gutters();
    let owned_ink = insets.owned_ink_pixels();
    let panel_box = match frame.assign_fit(
        cell,
        legend
            .as_ref()
            .map(|guide| (guide.allocation_width(), guide.allocation_height())),
        assigned_gutters,
        &scope,
    )? {
        FitOutcome::Measured(panel) => panel,
        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
    };

    let (result, geometry) = if panel_box == discovery_panel {
        (discovered, discovery)
    } else {
        let width =
            (panel_box.width() + assigned_gutters[0] + assigned_gutters[1] - minimum.0).max(0.0);
        selected = factory.apply_change(
            selected,
            match legend.as_ref() {
                Some(guide) if is_outside(position) => PlotAssignmentChange::OutsideGuide {
                    body: panel_box,
                    axis_label_width: width,
                    allocation: GuideAllocation::Width(guide.available_width()),
                },
                _ => PlotAssignmentChange::AxisInsets {
                    body: panel_box,
                    axis_label_width: width,
                },
            },
        )?;
        match measure_geometry(&factory, selected, role, guides, &scope)? {
            FitOutcome::Measured((allocation, result, geometry)) => {
                selected = allocation;
                (result, geometry)
            }
            FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
        }
    };
    let panel_axes = &result.axes;
    let mut matrix_endpoint_band = [0.0; 4];
    let chrome = if let Some(axes) = &panel_axes {
        let mut chrome = axes.geometry_snapshot()?;
        if let Some(plan) = &result.significance {
            plan.record_outside(&mut chrome)?;
        }
        Some(chrome)
    } else if let Some(crate::layout::interior::SelectedMarkPlan {
        payload: crate::layout::interior::MarkPayload::Matrix(payload),
        ..
    }) = result.marks.as_deref()
    {
        payload.observe_axes(round)?;
        matrix_endpoint_band = payload.endpoint_band();
        round.begin_owner(address)?;
        Some(payload.axis_geometry()?)
    } else {
        None
    };
    let mut gutters = result.grid_axis_gutters.unwrap_or([0.0; 4]);
    if let Some(axes) = &panel_axes {
        let required = axes.requirements();
        if matches!(
            factory.registered.policy.gutter_owner,
            crate::orchestrator::registration::GutterOwner::Root
                | crate::orchestrator::registration::GutterOwner::LocalPanel
        ) {
            // The root cell excludes only root-owned padding/title/caption.
            // Replace the entire axis reserve, allowing contraction as well as
            // growth without spending another component's reserved space.

            let clearance = request.panel_edge_lengths()?;
            for ((gutter, value), clearance) in gutters
                .iter_mut()
                .zip([required.left, required.right, required.bottom, required.top])
                .zip([
                    &clearance.left,
                    &clearance.right,
                    &clearance.bottom,
                    &clearance.top,
                ])
            {
                let quanta = crate::layout::kernel::LayoutScalar::from_css_pixels(
                    value,
                    crate::layout::kernel::SpatialRounding::Ceil,
                )?;
                // Retain the renderer's whole-pixel outward envelope after the
                // complete exact comfort+canonical-axis requirement.
                *gutter = crate::theme::composition::hard(&clearance.add_quanta(quanta)?)?.ceil();
            }
        }
    }
    if let Some(chrome) = &chrome {
        let axes = result.layout.projection.panel_box();
        // Parent tracks retain an outward pixel envelope of the frozen ink.
        if matches!(
            position,
            LegendPosition::OutsideLeftTop
                | LegendPosition::OutsideLeft
                | LegendPosition::OutsideLeftBottom
        ) {
            gutters[0] = chrome
                .bounds()
                .iter()
                .map(|ink| (axes.x0 - ink.left).max(0.0))
                .fold(gutters[0], f64::max)
                .ceil();
        }
        if matches!(
            position,
            LegendPosition::OutsideBottomLeft
                | LegendPosition::OutsideBottom
                | LegendPosition::OutsideBottomRight
        ) {
            gutters[2] = chrome
                .bounds()
                .iter()
                .map(|ink| (axes.y0 - ink.bottom).max(0.0))
                .fold(gutters[2], f64::max)
                .ceil();
        }
    }
    // A Canvas assigns Matrix its full track, but for automatic page
    // height those tracks still depend on the remaining width. Keep the
    // admitted horizontal axis envelope across tick reselection.
    let width_driven_height = selected.content_height
        || (kind == PlotKind::Matrix && factory.root.request.automatic_height());
    let mut gutter_request =
        round.request_panel_gutters(address, gutters, width_driven_height, panel_axes.as_ref())?;
    if matrix_endpoint_band.iter().any(|&extent| extent > 0.0) {
        let endpoint = round.request_insets(
            address,
            address,
            FeedbackKind::AxisEnvelope,
            matrix_endpoint_band,
        )?;
        gutter_request = gutter_request.or(endpoint);
    }
    if gutter_request.is_some() {
        round.miss(
            address,
            FitKind::Tick,
            &[gutter_request],
            "axis titles or tick labels require a changed parent gutter",
        )?;
    }
    let mut auto_candidate_index = None;
    let mut auto_annotation_miss = false;
    let mut resolved = match crate::layout::fit::outcome(
        legend
            .map(|legend| {
                let bounds = if position == LegendPosition::Auto {
                    let preferred = initial_auto_candidate(
                        &legend,
                        result.layout.projection.panel_box(),
                        geometry.bounds(),
                        legend_default,
                    )?;
                    let candidate =
                        auto_candidate_avoiding_panel_text(&result, &legend, preferred)?;
                    auto_annotation_miss = candidate.is_none();
                    // Keep provisional geometry for the failed preferred attempt;
                    // only a resolving pending assignment can make its miss provisional.
                    let index = candidate.unwrap_or(preferred);
                    auto_candidate_index = Some(index);
                    legend.inside_candidates(result.layout.projection.panel_box())?[index]
                } else {
                    resolve_box(
                        &legend,
                        &frame,
                        position,
                        legend_default,
                        result.layout.projection.panel_box(),
                        guide_panel(panel_box, assigned_gutters, position),
                        geometry.bounds(),
                    )?
                };
                Ok::<_, crate::layout::fit::PlanError>(ResolvedLegend { legend, bounds })
            })
            .transpose(),
    )? {
        FitOutcome::Measured(legend) => legend,
        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
    };
    let mut domain_request = None;
    let mut next_x = result.layout.projection.x_range();
    let mut next_y = result.layout.projection.y_range();
    let mark_expansions = result
        .marks
        .as_deref()
        .map_or([None; 2], |marks| match &marks.payload {
            crate::layout::interior::MarkPayload::Scatter(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Line(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Qq(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Regression(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Density(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Histogram(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Interaction(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Beeswarm(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Waterfall(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::StageFunnel(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Marginal(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Estimate(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Dumbbell(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Stem(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Errorbar(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Ticks(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Timeline(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Ellipse(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Ohlc(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Bars(payload) => payload.domain_expansions,
            crate::layout::interior::MarkPayload::Distribution(payload) => {
                let horizontal = factory.registered.source.kind()
                    == crate::plots::PlotKind::Ridgeline
                    || (factory.registered.source.kind() == crate::plots::PlotKind::Violin
                        && factory.registered.source.violin_orientation()
                            == crate::coordinates::Orientation::Horizontal);
                let sig_expansions = if horizontal {
                    [
                        result
                            .significance
                            .as_ref()
                            .filter(|plan| plan.y_range != next_x)
                            .map(|plan| DomainExpansion {
                                axis: ClearanceAxis::X,
                                limits: plan.y_range,
                            }),
                        None,
                    ]
                } else {
                    [
                        None,
                        result
                            .significance
                            .as_ref()
                            .filter(|plan| plan.y_range != next_y)
                            .map(|plan| DomainExpansion {
                                axis: ClearanceAxis::Y,
                                limits: plan.y_range,
                            }),
                    ]
                };
                crate::layout::interior::merge_mark_domain_expansions(
                    payload.domain_expansions,
                    sig_expansions,
                )
            }
            _ => [None; 2],
        });
    let configured_axes = match &selected.domains {
        crate::orchestrator::assignment::AxisDomainAssignments::Pair(pair)
        | crate::orchestrator::assignment::AxisDomainAssignments::Marginal {
            central: pair, ..
        } => [
            pair[0].provenance == crate::layout::RangeProvenance::Configured,
            pair[1].provenance == crate::layout::RangeProvenance::Configured,
        ],
        crate::orchestrator::assignment::AxisDomainAssignments::Matrix { .. } => [false, false],
    };
    let mut mark_requests = [None; 2];
    let mut count = 0;
    for expansion in mark_expansions.into_iter().flatten() {
        let axis_configured = match expansion.axis {
            ClearanceAxis::X => configured_axes[0],
            ClearanceAxis::Y => configured_axes[1],
        };
        if axis_configured {
            continue;
        }
        mark_requests[count] = submit_expansion(expansion, round)?;
        count += 1;
        match expansion.axis {
            ClearanceAxis::X => {
                next_x = (
                    next_x.0.min(expansion.limits.0),
                    next_x.1.max(expansion.limits.1),
                );
            }
            ClearanceAxis::Y => {
                next_y = (
                    next_y.0.min(expansion.limits.0),
                    next_y.1.max(expansion.limits.1),
                );
            }
        }
    }
    if count != 0 {
        round.miss(
            address,
            FitKind::OverlayCollision,
            &mark_requests[..count],
            "mark ink or significance requires automatic domain clearance",
        )?;
    }
    if let Some(legend) = &resolved {
        let collision = overlap_score_within_panel(
            legend.bounds,
            geometry.bounds(),
            legend.legend.metrics.font_size.max(6.0),
            result.layout.projection.panel_box(),
        );
        if is_inside(position) && collision > 0.0 && !auto_annotation_miss {
            let mut replacement_bounds = None;
            let expansion = if position == LegendPosition::Auto {
                let clearance = match crate::layout::fit::outcome(automatic_clearance(
                    kind,
                    registered,
                    &result,
                    &legend.legend,
                    geometry.bounds(),
                    legend_default,
                    auto_candidate_index.unwrap_or(0),
                ))? {
                    FitOutcome::Measured(clearance) => clearance,
                    FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
                };
                if let Some(clearance) = clearance {
                    auto_candidate_index = Some(clearance.candidate_index);
                    replacement_bounds = Some(
                        legend
                            .legend
                            .inside_candidates(result.layout.projection.panel_box())?
                            [clearance.candidate_index],
                    );
                    clearance.expansion
                } else {
                    None
                }
            } else {
                let preferred_edge = clearance_edge(
                    position,
                    legend.bounds,
                    result.layout.projection.panel_box(),
                );
                explicit_clearance(
                    kind,
                    registered,
                    &result,
                    &legend.legend,
                    legend.bounds,
                    preferred_edge,
                )?
            };
            if let Some(bounds) = replacement_bounds {
                resolved.as_mut().expect("resolved legend exists").bounds = bounds;
            }
            if let Some(DomainExpansion { axis, limits }) = expansion {
                domain_request = submit_expansion(DomainExpansion { axis, limits }, round)?;
                match axis {
                    ClearanceAxis::X => next_x = (next_x.0.min(limits.0), next_x.1.max(limits.1)),
                    ClearanceAxis::Y => next_y = (next_y.0.min(limits.0), next_y.1.max(limits.1)),
                }
            }
        }
    }
    let mut ink_request = None;
    round.observe_box(panel_box)?;
    round.observe_layout(&result.layout)?;
    // Actual scientific alpha identity remains observable even when no guide is
    // explained or placed locally. Native color/Matrix guides also retain their
    // complete descriptor rather than only captured geometry and text.
    round.observe_alpha(&factory.registered.guide.alpha)?;
    if let Some(guide) = &result.discrete_guide {
        round.observe_guide(guide)?;
    }
    round.observe_count(usize::from(result.numeric_presentation.is_some()))?;
    if let Some(presentation) = &result.numeric_presentation {
        presentation.observe_feedback(round)?;
    }
    if let Some(extras) = result
        .annotations
        .as_ref()
        .and_then(|plan| plan.extras.as_ref())
    {
        extras.observe_numeric(round)?;
    }
    if let Some(text) = &panel_axes {
        text.observe_feedback(round)?;
    }
    if let Some(crate::layout::interior::SelectedMarkPlan {
        payload: crate::layout::interior::MarkPayload::Marginal(payload),
        ..
    }) = result.marks.as_deref()
    {
        payload.observe_subpanels(round)?;
        round.begin_owner(address)?;
    }
    if let Some(crate::layout::interior::SelectedMarkPlan {
        payload: crate::layout::interior::MarkPayload::Beeswarm(payload),
        ..
    }) = result.marks.as_deref()
    {
        payload.observe_sources(round)?;
    }
    if let Some(crate::layout::interior::SelectedMarkPlan {
        payload: crate::layout::interior::MarkPayload::Waterfall(payload),
        ..
    }) = result.marks.as_deref()
    {
        payload.observe_sources(round)?;
    }
    if let Some(crate::layout::interior::SelectedMarkPlan {
        payload: crate::layout::interior::MarkPayload::StageFunnel(payload),
        ..
    }) = result.marks.as_deref()
    {
        payload.observe_sources(round)?;
    }
    // A pixel inset may extend beyond the root. Its physical tracks and
    // gutters fit the assigned frame; replay clips them to the visible part.
    let clipped_inset = address.segments().any(|s| s.role == AddressRole::Inset);
    if let Some(chrome) = &chrome {
        let (bound_left, bound_right, bound_bottom, bound_top) = if clipped_inset
            || factory.registered.policy.gutter_owner
                == crate::orchestrator::registration::GutterOwner::LocalPanel
        {
            (cell.x0, cell.x1, cell.y0, cell.y1)
        } else {
            let (width, height) = selected.dimensions.canvas_size().layout_dimensions()?;
            (0.0, width, 0.0, height)
        };
        let mut overflow = [0.0_f64; 4];
        for bounds in chrome.bounds() {
            round.observe_box(PixelRect::new(
                bounds.left,
                bounds.right,
                bounds.bottom,
                bounds.top,
            ))?;
            overflow[0] = overflow[0].max(bound_left - bounds.left);
            overflow[1] = overflow[1].max(bounds.right - bound_right);
            overflow[2] = overflow[2].max(bound_bottom - bounds.bottom);
            overflow[3] = overflow[3].max(bounds.top - bound_top);
        }
        // Measured composition axes are reserved by their parent grid, including
        // overflow from its provisional cell. A child reserve would count it twice.
        // A pending axis gutter already moves this ink inward next round. Only
        // the residual overflow belongs to the containing-frame ink reserve.
        let next_axis_gutters = round.next_axis_gutters(address);
        let current_axis_gutters = round.assigned_axis_gutters(address);
        let next_shared_alignment = round.next_insets(address, FeedbackKind::SharedAlignment);
        let current_shared_alignment = round.insets(address, FeedbackKind::SharedAlignment);
        for (index, extra) in overflow.iter_mut().enumerate() {
            let pending_axis = (next_axis_gutters[index] - current_axis_gutters[index]).max(0.0);
            let pending_shared =
                (next_shared_alignment[index] - current_shared_alignment[index]).max(0.0);
            *extra = (*extra - pending_axis - pending_shared).max(0.0);
        }
        if matches!(
            factory.registered.policy.gutter_owner,
            crate::orchestrator::registration::GutterOwner::Root
                | crate::orchestrator::registration::GutterOwner::LocalPanel
        ) && overflow.iter().any(|value| *value > 0.0)
        {
            let mut reserves = owned_ink;
            for (reserve, extra) in reserves.iter_mut().zip(overflow) {
                // Reserve outward rather than clamping a frozen text anchor.
                *reserve += extra.ceil();
            }
            ink_request =
                round.request_insets(address, address, FeedbackKind::OwnedInk, reserves)?;
            round.miss(
                address,
                FitKind::TrackOrResidual,
                &[ink_request],
                "axis ink requires a containing-frame reserve",
            )?;
        }
        chrome.observe_feedback(round)?;
    }
    let next_gutters = crate::orchestrator::assignment::next_assigned_gutters(round, address);
    let next_frame = match frame.assign_fit(
        cell,
        resolved.as_ref().map(|guide| {
            (
                guide.legend.allocation_width(),
                guide.legend.allocation_height(),
            )
        }),
        next_gutters,
        &FitScope::new(address, round.attempt_ordinal(address)),
    )? {
        crate::layout::fit::FitOutcome::Measured(panel) => panel,
        crate::layout::fit::FitOutcome::Miss(reason) => {
            // Content height and outside flow use consumed insets. Changed
            // gutters must reach their parent before residual height is final.
            if selected.content_height
                || (is_outside(position) && resolved.is_some())
                || (rail_split.is_some() && (gutter_request.is_some() || ink_request.is_some()))
            {
                round.miss(
                    address,
                    reason.reason.kind,
                    &[gutter_request, ink_request],
                    reason.message,
                )?;
            } else {
                round.record_failure(reason)?;
            }
            panel_box
        }
    };
    let axes = result.layout.projection.panel_box();
    let next_axes = PixelRect::new(
        axes.x0 + next_frame.x0 - panel_box.x0,
        axes.x1 + next_frame.x1 - panel_box.x1,
        axes.y0 + next_frame.y0 - panel_box.y0,
        axes.y1 + next_frame.y1 - panel_box.y1,
    );
    let next_projection = crate::layout::Projection::new(next_x, next_y, next_axes.as_tuple())
        .with_categories(result.layout.projection.category_counts())
        .with_transforms_from(&result.layout.projection);
    if let Some(legend) = &resolved {
        let mut resolving_auto_bounds = None;
        if auto_annotation_miss && (gutter_request.is_some() || ink_request.is_some()) {
            let candidates = legend.legend.inside_candidates(next_axes)?;
            let preferred = auto_candidate_index.expect("automatic preferred attempt");
            for offset in 0..candidates.len() {
                let bounds = candidates[(preferred + offset) % candidates.len()];
                if legend.legend.fits_inside(bounds, next_axes)?
                    && crate::decorations::panel_text::conflict_resolved_by_assignment(
                        &result.panel_text,
                        next_axes,
                        bounds,
                    )
                {
                    resolving_auto_bounds = Some(bounds);
                    break;
                }
            }
        }
        let next_bounds = if position == LegendPosition::Auto {
            if let Some(bounds) = resolving_auto_bounds {
                bounds
            } else {
                legend.legend.inside_candidates(next_axes)?
                    [auto_candidate_index.expect("automatic legend candidate")]
            }
        } else {
            resolve_box(
                &legend.legend,
                &frame,
                position,
                legend_default,
                next_axes,
                guide_panel(next_frame, next_gutters, position),
                geometry.bounds(),
            )?
        };
        let allocation_requests = [gutter_request, ink_request];
        if is_outside(position) {
            if let Some(chrome) = &chrome {
                for ink in chrome.bounds() {
                    let overlaps =
                        |left: f64, right: f64, bottom: f64, top: f64, guide: LegendBox| {
                            left < guide.right
                                && right > guide.left
                                && bottom < guide.top
                                && top > guide.bottom
                        };
                    if overlaps(ink.left, ink.right, ink.bottom, ink.top, legend.bounds) {
                        let dx = next_axes.x0 - axes.x0;
                        let dy = next_axes.y0 - axes.y0;
                        let resolved = !overlaps(
                            ink.left + dx,
                            ink.right + dx,
                            ink.bottom + dy,
                            ink.top + dy,
                            next_bounds,
                        );
                        round.miss(
                            address,
                            FitKind::TrackOrResidual,
                            if resolved { &allocation_requests } else { &[] },
                            "outside guide overlaps measured axis ink in its containing frame",
                        )?;
                        break;
                    }
                }
            }
        }
        if is_inside(position) {
            let corner = crate::decorations::panel_text::conflicting_legend_annotation(
                &result.panel_text,
                legend.bounds,
            );
            if let Some(corner) = corner {
                let resolved_by_assignment = (!auto_annotation_miss
                    || resolving_auto_bounds.is_some())
                    && crate::decorations::panel_text::conflict_resolved_by_assignment(
                        &result.panel_text,
                        next_axes,
                        next_bounds,
                    );
                let message = if auto_annotation_miss {
                    "automatic legend cannot avoid the configured panel text annotations; hide the legend or choose an outside legend position".to_owned()
                } else {
                    format!("panel text annotation at {corner:?} is incompatible with the resolved inside legend; hide the legend or choose an outside legend position")
                };
                round.miss(
                    address,
                    FitKind::OverlayCollision,
                    if resolved_by_assignment {
                        &allocation_requests
                    } else {
                        &[]
                    },
                    message,
                )?;
            }
            let fits = legend.legend.fits_inside(legend.bounds, axes)?;
            let overlap = overlap_score_within_panel(
                legend.bounds,
                geometry.bounds(),
                legend.legend.metrics.font_size.max(6.0),
                axes,
            );
            if !fits || overlap > 0.0 {
                let annotations = &result.panel_text;
                let allocation_can_help = legend.legend.fits_inside(next_bounds, next_axes)?
                    && geometry.overlap_after_assignment(
                        axes,
                        next_axes,
                        crate::render::geometry::GeometryBox {
                            left: next_bounds.left,
                            right: next_bounds.right,
                            bottom: next_bounds.bottom,
                            top: next_bounds.top,
                            weight: 1.0,
                        },
                        legend.legend.metrics.font_size.max(6.0),
                        |plan| {
                            annotations
                                .iter()
                                .find(|annotation| annotation.text_plan == *plan)
                                .map(|annotation| annotation.placement_in(next_axes))
                        },
                    )? <= 0.0;
                let requests = [
                    if fits { domain_request } else { None },
                    if allocation_can_help {
                        gutter_request
                    } else {
                        None
                    },
                    if allocation_can_help {
                        ink_request
                    } else {
                        None
                    },
                ];
                let placement = if position == LegendPosition::Auto {
                    "automatic legend".to_owned()
                } else {
                    format!("explicit inside legend {position:?}")
                };
                round.miss(address, FitKind::OverlayCollision, &requests, format!("{placement} cannot fit inside the plot without overlapping recorded geometry (in_bounds={fits}, overlap_score={overlap:.3}); increase the canvas, shorten legend labels, choose an outside position, or provide more automatic axis range"))?;
            }
        } else {
            let fits_track = |panel: PixelRect| {
                (!frame.vertical() || legend.legend.allocation_height() <= panel.height())
                    && (!frame.horizontal() || legend.legend.allocation_width() <= panel.width())
            };
            if !fits_track(panel_box) {
                round.miss(
                    address,
                    FitKind::TrackOrResidual,
                    if fits_track(next_frame) {
                        &allocation_requests
                    } else {
                        &[]
                    },
                    "measured outside legend does not fit its assigned frame track",
                )?;
            }
        }
    }
    for annotation in &result.deferred_annotation_text {
        round.observe_text(&annotation.plan)?;
    }
    if let Some(significance) = &result.significance {
        round.observe_number(significance.y_range.0)?;
        round.observe_number(significance.y_range.1)?;
        for bracket in &significance.brackets {
            round.observe_text(&bracket.label.plan)?;
        }
    }
    // The snapshot includes the ordered bounds and weights. Check overflow
    // against the same snapshot without recording every primitive twice.
    geometry.observe_feedback(round)?;
    let (width, height) = selected.dimensions.canvas_size().layout_dimensions()?;
    let root_ink = if clipped_inset {
        &[][..]
    } else {
        geometry.bounds()
    };
    for bounds in root_ink {
        crate::operation::check()?;
        if bounds.left < 0.0
            || bounds.right > width
            || bounds.bottom < 0.0
            || (!selected.content_height && bounds.top > height)
        {
            if result.grid_axis_gutters.is_some()
                && chrome
                    .as_ref()
                    .is_some_and(|axes| axes.bounds().contains(bounds))
            {
                // The Grid's frozen outer axes have their own concrete gutter/ink request above.
                continue;
            }
            let declared = result
                .deferred_annotation_text
                .iter()
                .map(|text| &text.plan)
                .chain(
                    result
                        .producer_text
                        .iter()
                        .filter(|_| matches!(kind, PlotKind::Waterfall | PlotKind::StageFunnel))
                        .map(|text| &text.plan),
                )
                .chain(
                    result
                        .significance
                        .iter()
                        .flat_map(|plan| plan.brackets.iter().map(|bracket| &bracket.label.plan)),
                );
            let resolved_by_projection = geometry.text_overflow_resolved(
                *bounds,
                PixelRect::new(0.0, width, 0.0, height),
                &result.layout.projection,
                &next_projection,
                declared,
            )?;
            let requests = [
                gutter_request,
                ink_request,
                domain_request,
                mark_requests[0],
                mark_requests[1],
            ];
            round.miss(
                address,
                FitKind::OverlayCollision,
                if resolved_by_projection {
                    &requests
                } else {
                    &[]
                },
                "unowned painted geometry lies outside the exact root",
            )?;
        }
    }
    round.observe_count(usize::from(auto_annotation_miss))?;
    round.observe_count(auto_candidate_index.map_or(0, |index| index + 1))?;
    round.observe_count(usize::from(resolved.is_some()))?;
    if let Some(legend) = &resolved {
        let available_width = match selected.guide.allocation {
            Some(GuideAllocation::Width(width)) if is_outside(position) => width,
            _ => legend.legend.available_width(),
        };
        legend.observe_feedback(round, available_width)?;
    }
    selected.insets = insets;
    let base_preference_height =
        crate::orchestrator::assignment::completion_frame(kind, &selected, &result).height();
    let mut rail_height_change = 0.;
    let preference_height = if let Some(split) = rail_split {
        let mut top_bottom = 0.0_f64;
        let mut left_right = 0.0_f64;
        if let Some(set) = factory.intrinsic.rail_set() {
            for track in &split.tracks {
                let rail = &set.rails[track.index];
                let (hard, pref) = rail
                    .intrinsic
                    .hard_and_preferred(Some(round))
                    .unwrap_or(((0.0, 0.0), (0.0, 0.0)));
                if track.side.is_horizontal() {
                    top_bottom += track.track.height() + track.gap;
                    continue;
                }
                let mut height = pref.1.max(hard.1);
                if rail.intrinsic.width_dependent() {
                    let rail_address = address.child(
                        AddressRole::ComponentRail,
                        u32::try_from(rail.index).map_err(|_| {
                            Error::Render("component rail address overflowed".into())
                        })?,
                    )?;
                    let rail_scope = FitScope::new(&rail_address, scope.ordinal);
                    height = match rail.intrinsic.natural_height(
                        track.track.width(),
                        &rail_scope,
                        &request,
                    )? {
                        FitOutcome::Measured(value) => value.max(hard.1),
                        FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
                    };
                }
                left_right = left_right.max(height);
            }
        }
        let content_height = base_preference_height.max(left_right);
        if selected.content_height && !selected.fill_content_height && plot.has_axis_rails() {
            // The automatic root completes at the selected frame, not the
            // preliminary integral height used during track allocation.
            rail_height_change = content_height - split.content.height();
        }
        content_height + top_bottom
    } else {
        base_preference_height
    };
    let preference = selected.content_height.then(|| {
        std::sync::Arc::new(crate::orchestrator::assignment::PlotFrameHeightPreference {
            height: preference_height,
        })
    });
    let layers = PlotLayerNames::prepare(&factory.context(&selected, guides, &scope)?)?;
    let panel_path = factory.registered.scope.panel_path();
    let mut rails = Vec::new();
    if let (Some(split), Some(set)) = (rail_split, factory.intrinsic.rail_set()) {
        let (root_w, root_h) = selected.dimensions.canvas_size().layout_dimensions()?;
        crate::layout::fit::reserve(
            &mut rails,
            split.tracks.len(),
            "measured Plot component rails",
        )?;
        let automatic_height = factory.root.request.automatic_height();
        let scope_ordinal = scope.ordinal;
        for track in &split.tracks {
            crate::operation::check()?;
            let rail = &set.rails[track.index];
            let rail_address = address.child(
                AddressRole::ComponentRail,
                u32::try_from(rail.index)
                    .map_err(|_| Error::Render("component rail address overflowed".into()))?,
            )?;
            let rail_scope = FitScope::new(&rail_address, scope_ordinal);
            let layer_name =
                match crate::orchestrator::registration::render_name(Some(factory.registered)) {
                    Some(name) => format!("{name}-component-{}", rail.index),
                    None => format!("component-{}", rail.index),
                };
            let owner = rail.owner_panel(&panel_path);
            let track = track.at_content_height_change(rail_height_change);
            if rail.external_target(selected.plot_id.slot).is_some() {
                rails.push(MeasuredPlotRail {
                    track,
                    owner,
                    panel: None,
                });
                continue;
            }
            let plan = match crate::canvas::plot_rail::select_plot_rail(
                rail,
                track,
                &result,
                (root_w, root_h),
                &factory.registered.scope.occurrence,
                &panel_path,
                layer_name,
                &request,
                factory.operation,
                &rail_scope,
                round,
                automatic_height,
            )? {
                FitOutcome::Measured(plan) => plan,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            rails.push(MeasuredPlotRail {
                track,
                owner,
                panel: plan,
            });
        }
        let mut rail_geometry = GeometrySnapshot::new();
        for rail in &rails {
            if let Some(panel) = &rail.panel {
                panel.observe_geometry(&mut rail_geometry)?;
            }
        }
        rail_geometry.observe_feedback(round)?;
    }
    Ok(FitOutcome::Measured(crate::data::source::source_arc(
        MeasuredPlotPlan {
            plot_id: selected.plot_id.clone(),
            panel_path,
            selected,
            preference,
            panel_box,
            minimum_body: minimum,
            result,
            legend: resolved,
            layers: Some(layers),
            rails,
            surface: request.surfaces.plot_panel,
        },
    )?))
}

fn measure_geometry(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    entry: PlotMeasureAssignment,
    role: LegendRole,
    guides: GuideConsumption<'_>,
    scope: &FitScope,
) -> Result<
    crate::layout::fit::FitOutcome<(PlotMeasureAssignment, PlotRenderResult, GeometrySnapshot)>,
    Error,
> {
    use crate::decorations::legend::discrete::scoped::GuideUse;
    use crate::layout::fit::{self, FitOutcome};
    let guide_use = if crate::orchestrator::registration::legend_policy(
        factory.registered.source,
        Some(factory.registered),
    ) == LegendPolicy::Hidden
    {
        GuideUse::Hidden
    } else if role == LegendRole::Suppressed {
        GuideUse::SharedSuppressed
    } else {
        GuideUse::Local
    };
    let guides = GuideConsumption {
        use_kind: guide_use,
        ..guides
    };
    match fit::outcome(crate::orchestrator::measure_plot(
        factory, entry, guides, scope,
    ))? {
        FitOutcome::Measured((assignment, result)) => {
            let mut geometry = GeometrySnapshot::new();
            geometry.append(
                &result
                    .marks
                    .as_ref()
                    .ok_or_else(|| Error::Render("selected mark plan missing".into()))?
                    .geometry,
            )?;
            geometry.append(
                &result
                    .annotations
                    .as_ref()
                    .ok_or_else(|| Error::Render("selected annotation plan missing".into()))?
                    .geometry,
            )?;
            Ok(FitOutcome::Measured((assignment, result, geometry)))
        }
        FitOutcome::Miss(failure) => Ok(FitOutcome::Miss(failure)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClearanceEdge {
    Left,
    Right,
    Bottom,
    Top,
}

#[derive(Debug, Clone, Copy)]
struct AutomaticClearance {
    candidate_index: usize,
    expansion: Option<DomainExpansion>,
}

fn clearance_edge(position: LegendPosition, legend: LegendBox, panel: PixelRect) -> ClearanceEdge {
    match position {
        LegendPosition::InsideRightTop
        | LegendPosition::InsideRight
        | LegendPosition::InsideRightBottom => ClearanceEdge::Right,
        LegendPosition::InsideLeftTop
        | LegendPosition::InsideLeft
        | LegendPosition::InsideLeftBottom => ClearanceEdge::Left,
        LegendPosition::InsideBottomLeft
        | LegendPosition::InsideBottom
        | LegendPosition::InsideBottomRight => ClearanceEdge::Bottom,
        LegendPosition::Auto
        | LegendPosition::InsideTopLeft
        | LegendPosition::InsideTop
        | LegendPosition::InsideTopRight => ClearanceEdge::Top,
        _ => {
            let distances = [
                (legend.left - panel.x0, ClearanceEdge::Left),
                (panel.x1 - legend.right, ClearanceEdge::Right),
                (legend.bottom - panel.y0, ClearanceEdge::Bottom),
                (panel.y1 - legend.top, ClearanceEdge::Top),
            ];
            distances
                .into_iter()
                .min_by(|left, right| left.0.total_cmp(&right.0))
                .map_or(ClearanceEdge::Top, |(_, edge)| edge)
        }
    }
}

fn automatic_clearance(
    kind: PlotKind,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    result: &PlotRenderResult,
    legend: &Legend,
    geometry: &[crate::render::geometry::GeometryBox],
    default: LegendDefault,
    current_candidate: usize,
) -> Result<Option<AutomaticClearance>, crate::layout::fit::PlanError> {
    match default {
        LegendDefault::TopRight(clearance) => top_right_clearance(
            kind,
            registered,
            result,
            legend,
            geometry,
            clearance,
            current_candidate,
        ),
        LegendDefault::LowestOverlap | LegendDefault::SelfManaged => {
            lowest_overlap_clearance(kind, registered, result, legend, geometry)
        }
    }
}

fn top_right_clearance(
    kind: PlotKind,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    result: &PlotRenderResult,
    legend: &Legend,
    geometry: &[crate::render::geometry::GeometryBox],
    clearance: LegendClearance,
    current_candidate: usize,
) -> Result<Option<AutomaticClearance>, crate::layout::fit::PlanError> {
    let margin = legend.metrics.font_size.max(6.0);
    let candidates = legend.inside_candidates(result.layout.projection.panel_box())?;
    for (candidate_index, bounds) in candidates
        .iter()
        .copied()
        .enumerate()
        .skip(current_candidate)
    {
        if crate::decorations::panel_text::conflicting_legend_annotation(&result.panel_text, bounds)
            .is_some()
        {
            continue;
        }
        if !legend.fits_inside(bounds, result.layout.projection.panel_box())? {
            continue;
        }
        if overlap_score_within_panel(
            bounds,
            geometry,
            margin,
            result.layout.projection.panel_box(),
        ) <= 0.0
        {
            return Ok(Some(AutomaticClearance {
                candidate_index,
                expansion: None,
            }));
        }
        for edge in candidate_edges(candidate_index, clearance) {
            if let Some(expansion) =
                expanded_axis_limits(kind, registered, result, legend, bounds, edge)?
            {
                return Ok(Some(AutomaticClearance {
                    candidate_index,
                    expansion: Some(expansion),
                }));
            }
        }
    }
    Ok(None)
}

fn candidate_edges(index: usize, clearance: LegendClearance) -> [ClearanceEdge; 2] {
    let horizontal = match index {
        0 | 2 => ClearanceEdge::Right,
        _ => ClearanceEdge::Left,
    };
    let vertical = match index {
        0 | 1 => ClearanceEdge::Top,
        _ => ClearanceEdge::Bottom,
    };
    match clearance {
        LegendClearance::HorizontalMaximum => [horizontal, vertical],
        LegendClearance::VerticalMaximum => [vertical, horizontal],
    }
}

fn lowest_overlap_clearance(
    kind: PlotKind,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    result: &PlotRenderResult,
    legend: &Legend,
    geometry: &[crate::render::geometry::GeometryBox],
) -> Result<Option<AutomaticClearance>, crate::layout::fit::PlanError> {
    let margin = legend.metrics.font_size.max(6.0);
    let candidates = legend.inside_candidates(result.layout.projection.panel_box())?;
    let edges = [
        [ClearanceEdge::Right, ClearanceEdge::Top],
        [ClearanceEdge::Left, ClearanceEdge::Top],
        [ClearanceEdge::Right, ClearanceEdge::Bottom],
        [ClearanceEdge::Left, ClearanceEdge::Bottom],
    ];

    let mut best = None;
    for (candidate_index, bounds) in candidates.into_iter().enumerate() {
        if !legend.fits_inside(bounds, result.layout.projection.panel_box())?
            || crate::decorations::panel_text::conflicting_legend_annotation(
                &result.panel_text,
                bounds,
            )
            .is_some()
        {
            continue;
        }
        for (edge_index, edge) in edges[candidate_index].into_iter().enumerate() {
            let Some(DomainExpansion { axis, limits }) =
                expanded_axis_limits(kind, registered, result, legend, bounds, edge)?
            else {
                continue;
            };
            let range = match axis {
                ClearanceAxis::X => result.layout.projection.x_range(),
                ClearanceAxis::Y => result.layout.projection.y_range(),
            };
            let candidate = (
                overlap_score_within_panel(
                    bounds,
                    geometry,
                    margin,
                    result.layout.projection.panel_box(),
                ),
                expansion_ratio(range, limits)?,
                candidate_index,
                edge_index,
                axis,
                limits,
            );
            if best.as_ref().is_none_or(
                |current: &(f64, f64, usize, usize, ClearanceAxis, (f64, f64))| {
                    candidate
                        .0
                        .total_cmp(&current.0)
                        .then_with(|| candidate.1.total_cmp(&current.1))
                        .then_with(|| candidate.2.cmp(&current.2))
                        .then_with(|| candidate.3.cmp(&current.3))
                        .is_lt()
                },
            ) {
                best = Some(candidate);
            }
        }
    }
    Ok(best.map(
        |(_, _, candidate_index, _, axis, limits)| AutomaticClearance {
            candidate_index,
            expansion: Some(DomainExpansion { axis, limits }),
        },
    ))
}

fn explicit_clearance(
    kind: PlotKind,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    result: &PlotRenderResult,
    legend: &Legend,
    bounds: LegendBox,
    preferred_edge: ClearanceEdge,
) -> Result<Option<DomainExpansion>, Error> {
    let mut best = None;
    for (index, edge) in [
        preferred_edge,
        ClearanceEdge::Left,
        ClearanceEdge::Right,
        ClearanceEdge::Bottom,
        ClearanceEdge::Top,
    ]
    .into_iter()
    .enumerate()
    {
        let Some(DomainExpansion { axis, limits }) =
            expanded_axis_limits(kind, registered, result, legend, bounds, edge)?
        else {
            continue;
        };
        let range = match axis {
            ClearanceAxis::X => result.layout.projection.x_range(),
            ClearanceAxis::Y => result.layout.projection.y_range(),
        };
        let expansion = expansion_ratio(range, limits)?;
        if best
            .as_ref()
            .is_none_or(|current: &(f64, usize, ClearanceAxis, (f64, f64))| {
                expansion
                    .total_cmp(&current.0)
                    .then_with(|| index.cmp(&current.1))
                    .is_lt()
            })
        {
            best = Some((expansion, index, axis, limits));
        }
    }
    Ok(best.map(|(_, _, axis, limits)| DomainExpansion { axis, limits }))
}

fn clearance_finite(value: f64, operation: &str) -> Result<f64, Error> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::Render(
            format!("legend clearance arithmetic overflow in {operation}").into(),
        ))
    }
}

fn expansion_ratio(range: (f64, f64), limits: (f64, f64)) -> Result<f64, Error> {
    let original = clearance_finite(range.1 - range.0, "original domain span")?;
    let expanded = clearance_finite(limits.1 - limits.0, "expanded domain span")?;
    if original <= 0.0 || expanded <= 0.0 {
        return Err(Error::Render(
            "legend clearance requires positive domain spans".into(),
        ));
    }
    let ratio = clearance_finite(expanded / original, "expansion ratio")?;
    if ratio < 1.0 {
        return Err(Error::Render(
            "legend clearance ratio cannot shrink a domain".into(),
        ));
    }
    Ok(ratio)
}

fn overlap_score_within_panel(
    legend: LegendBox,
    geometry: &[crate::render::geometry::GeometryBox],
    margin: f64,
    panel: PixelRect,
) -> f64 {
    let legend = crate::render::geometry::GeometryBox {
        left: legend.left,
        right: legend.right,
        bottom: legend.bottom,
        top: legend.top,
        weight: 1.0,
    };
    geometry
        .iter()
        .filter_map(|bounds| {
            let clipped = crate::render::geometry::GeometryBox {
                left: bounds.left.max(panel.x0),
                right: bounds.right.min(panel.x1),
                bottom: bounds.bottom.max(panel.y0),
                top: bounds.top.min(panel.y1),
                weight: bounds.weight,
            };
            (clipped.left <= clipped.right && clipped.bottom <= clipped.top).then_some(clipped)
        })
        .map(|bounds| bounds.overlap_area(legend, margin))
        .sum()
}

fn expanded_axis_limits(
    kind: PlotKind,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    result: &PlotRenderResult,
    legend: &Legend,
    bounds: LegendBox,
    edge: ClearanceEdge,
) -> Result<Option<DomainExpansion>, Error> {
    let panel = result.layout.projection.panel_box();
    let width = clearance_finite(panel.width(), "panel width")?;
    let height = clearance_finite(panel.height(), "panel height")?;
    if width <= 0.0 || height <= 0.0 {
        return Err(Error::Render(
            "legend clearance requires positive panel spans".into(),
        ));
    }
    let margin = legend.metrics.font_size.max(6.0);
    let (axis, range, fraction, expand_minimum) = match edge {
        ClearanceEdge::Left if result.x_domain == crate::spec::AxisDomain::Continuous => (
            ClearanceAxis::X,
            result.layout.projection.x_range(),
            (panel.x1 - bounds.right - margin) / width,
            true,
        ),
        ClearanceEdge::Right if result.x_domain == crate::spec::AxisDomain::Continuous => (
            ClearanceAxis::X,
            result.layout.projection.x_range(),
            (bounds.left - margin - panel.x0) / width,
            false,
        ),
        ClearanceEdge::Bottom if result.y_domain == crate::spec::AxisDomain::Continuous => (
            ClearanceAxis::Y,
            result.layout.projection.y_range(),
            (panel.y1 - bounds.top - margin) / height,
            true,
        ),
        ClearanceEdge::Top if result.y_domain == crate::spec::AxisDomain::Continuous => (
            ClearanceAxis::Y,
            result.layout.projection.y_range(),
            (bounds.bottom - margin - panel.y0) / height,
            false,
        ),
        _ => return Ok(None),
    };
    let raw_windows = registered.raw_windows();
    if matches!(axis, ClearanceAxis::X) && raw_windows[0].is_some()
        || matches!(axis, ClearanceAxis::Y) && raw_windows[1].is_some()
    {
        return Ok(None);
    }
    let (minimum, maximum) = range;
    if bar_expansion_moves_zero_anchor(kind, axis, range, expand_minimum) {
        return Ok(None);
    }
    clearance_finite(minimum, "domain minimum")?;
    clearance_finite(maximum, "domain maximum")?;
    let span = clearance_finite(maximum - minimum, "original domain span")?;
    let fraction = clearance_finite(fraction, "available panel fraction")?;
    if span <= 0.0 {
        return Err(Error::Render(
            "legend clearance requires a positive domain span".into(),
        ));
    }
    if fraction <= 0.05 {
        return Ok(None);
    }
    let expanded_span = clearance_finite(
        span / fraction.clamp(0.05, 0.95) * 1.05,
        "expanded domain span",
    )?;
    let limits = if expand_minimum {
        (maximum - expanded_span, maximum)
    } else {
        (minimum, minimum + expanded_span)
    };
    clearance_finite(limits.0, "expanded domain minimum")?;
    clearance_finite(limits.1, "expanded domain maximum")?;
    expansion_ratio(range, limits)?;
    Ok((limits != range).then_some(DomainExpansion { axis, limits }))
}

fn bar_expansion_moves_zero_anchor(
    kind: PlotKind,
    axis: ClearanceAxis,
    range: (f64, f64),
    expand_minimum: bool,
) -> bool {
    let numeric_bar_axis = matches!(
        (kind, axis),
        (PlotKind::Bar | PlotKind::StackedBar, ClearanceAxis::Y)
            | (
                PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar,
                ClearanceAxis::X
            )
    );
    numeric_bar_axis && ((expand_minimum && range.0 == 0.0) || (!expand_minimum && range.1 == 0.0))
}

fn auto_candidate_avoiding_panel_text(
    result: &PlotRenderResult,
    legend: &Legend,
    preferred: usize,
) -> Result<Option<usize>, Error> {
    let panel = result.layout.projection.panel_box();
    let candidates = legend.inside_candidates(panel)?;
    for offset in 0..candidates.len() {
        let index = (preferred + offset) % candidates.len();
        if crate::decorations::panel_text::conflict_resolved_by_assignment(
            &result.panel_text,
            panel,
            candidates[index],
        ) {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

fn guide_panel(mut panel: PixelRect, gutters: [f64; 4], position: LegendPosition) -> PixelRect {
    match position {
        LegendPosition::OutsideLeftTop
        | LegendPosition::OutsideLeft
        | LegendPosition::OutsideLeftBottom => panel.x0 -= gutters[0],
        LegendPosition::OutsideRightTop
        | LegendPosition::OutsideRight
        | LegendPosition::OutsideRightBottom => panel.x1 += gutters[1],
        LegendPosition::OutsideBottomLeft
        | LegendPosition::OutsideBottom
        | LegendPosition::OutsideBottomRight => panel.y0 -= gutters[2],
        LegendPosition::OutsideTopLeft
        | LegendPosition::OutsideTop
        | LegendPosition::OutsideTopRight => panel.y1 += gutters[3],
        _ => {}
    }
    panel
}

fn initial_auto_candidate(
    legend: &Legend,
    panel: PixelRect,
    geometry: &[crate::render::geometry::GeometryBox],
    default: LegendDefault,
) -> Result<usize, Error> {
    Ok(match default {
        LegendDefault::TopRight(_) | LegendDefault::SelfManaged => 0,
        LegendDefault::LowestOverlap => {
            let margin = legend.metrics.font_size.max(6.0);
            legend
                .inside_candidates(panel)?
                .iter()
                .enumerate()
                .min_by(|(_, left), (_, right)| {
                    overlap_score_within_panel(**left, geometry, margin, panel).total_cmp(
                        &overlap_score_within_panel(**right, geometry, margin, panel),
                    )
                })
                .map_or(0, |(index, _)| index)
        }
    })
}

fn resolve_box(
    legend: &Legend,
    frame: &AssignedGuideFrame,
    position: LegendPosition,
    default: LegendDefault,
    axes: PixelRect,
    reserved_panel: PixelRect,
    geometry: &[crate::render::geometry::GeometryBox],
) -> Result<LegendBox, Error> {
    match position {
        LegendPosition::Auto => Ok(legend.inside_candidates(axes)?
            [initial_auto_candidate(legend, axes, geometry, default)?]),
        LegendPosition::InsideTopLeft | LegendPosition::InsideLeftTop => {
            legend.aligned_inside_box(axes, 0.0, 1.0)
        }
        LegendPosition::InsideTop => legend.aligned_inside_box(axes, 0.5, 1.0),
        LegendPosition::InsideTopRight | LegendPosition::InsideRightTop => {
            legend.aligned_inside_box(axes, 1.0, 1.0)
        }
        LegendPosition::InsideRight => legend.aligned_inside_box(axes, 1.0, 0.5),
        LegendPosition::InsideRightBottom | LegendPosition::InsideBottomRight => {
            legend.aligned_inside_box(axes, 1.0, 0.0)
        }
        LegendPosition::InsideBottomLeft | LegendPosition::InsideLeftBottom => {
            legend.aligned_inside_box(axes, 0.0, 0.0)
        }
        LegendPosition::InsideBottom => legend.aligned_inside_box(axes, 0.5, 0.0),
        LegendPosition::InsideLeft => legend.aligned_inside_box(axes, 0.0, 0.5),
        LegendPosition::OutsideRightTop
        | LegendPosition::OutsideRight
        | LegendPosition::OutsideRightBottom
        | LegendPosition::OutsideLeftTop
        | LegendPosition::OutsideLeft
        | LegendPosition::OutsideLeftBottom
        | LegendPosition::OutsideTopLeft
        | LegendPosition::OutsideTop
        | LegendPosition::OutsideTopRight
        | LegendPosition::OutsideBottomLeft
        | LegendPosition::OutsideBottom
        | LegendPosition::OutsideBottomRight => {
            let rect = frame.place(
                reserved_panel,
                (legend.allocation_width(), legend.allocation_height()),
            );
            legend.box_at(rect.x0, rect.y0)
        }
    }
}
