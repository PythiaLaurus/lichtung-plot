//! Heterogeneous plot composition on one canvas.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use crate::Error;

use crate::coordinates::AxisRef;
use crate::decorations::legend::discrete::scoped::{
    GuideAllocation, GuideConsumption, GuideUse, SUPPRESSED_GUIDES,
};
use crate::decorations::legend::{GuidePlacement, Legend};
use crate::decorations::plan::children::MeasurementPhase;
use crate::layout::canvas::EdgeSpaceRequirements;
use crate::layout::fit::{FitFailure, FitOutcome, FitScope};
use crate::layout::kernel::{FeedbackKind, FitKind};
use crate::layout::{PaintRole, PanelPath, PanelStep, PixelRect, RootFramePlan};
use crate::orchestrator::assignment::{
    GuideTrialAssignment, ParentInsets, PlotAllocationInputs, PlotMeasureAssignmentFactory,
    PlotMeasureDimensions, RootAssignment,
};
use crate::orchestrator::plan::{MeasuredOwnedPlan, MeasuredRootContent};
use crate::orchestrator::registration::PlotOccurrenceId;
use crate::orchestrator::root::{
    CanvasAnchor, CanvasHeaderRole, CanvasHeaderSource, CompositionIntrinsics, GridSlot,
    PreparedCanvasTopology, PreparedComposition, Root, RootSource,
};
use crate::render::backend::{with_layer, with_paint, Backend};
use crate::spec::AxisDomain;
use crate::spec::PlotMeasureContext;
use crate::text::target::LayoutTextSlot;
use crate::theme::ResolvedTheme;
#[cfg(test)]
use crate::Plot;
use crate::{
    formatting::Labels,
    guides::{CanvasLegendPolicy, LegendComposition},
    plots::PlotKind,
    Output, Theme,
};

mod alignment;
mod axis;
mod data_access;
pub(crate) mod element_panel;
pub(crate) mod guide_panel;
mod placement;
pub(crate) mod plot_rail;
pub(crate) mod standalone_axis;
pub use alignment::AlignmentGroup;
pub(crate) use placement::Placements;
pub use placement::{PanelContent, PanelSlot, ReservedSlot};
mod plot_text;
pub(crate) mod recipe;
mod report;
mod scale;
mod sizing;
pub(crate) mod style;
pub(crate) use sizing::HeightMeasurements;
mod text_clear;
pub(crate) mod text_panel;
mod tracks;

#[cfg(test)]
pub(crate) mod lifecycle_tests;
#[cfg(test)]
mod nested_tests;

#[cfg(test)]
thread_local! {
    pub(crate) static CANVAS_SCENE_RENDER_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static CANVAS_ASSIGNED_PANEL_EVIDENCE: std::cell::RefCell<Vec<(PixelRect, PixelRect)>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct OwnedCanvasPlot {
    anchor: crate::orchestrator::root::GridSlot,
    plot: Arc<crate::decorations::plan::MeasuredPlotPlan>,
    extra_grid: Option<crate::layout::panel::GridPlan>,
    prose: crate::decorations::title_block::plan::RootTitleBlockPlan,
    prose_layer: String,
    legend: Option<(String, crate::decorations::legend::LegendDrawPlan)>,
}

use crate::decorations::legend::discrete::{GuideSlot, PreparedGuide};

pub(crate) struct OwnedCanvasPlan {
    level_id: usize,
    grid: tracks::CanvasGridAssignment,
    axes: Vec<axis::AxisPanel>,
    plots: Vec<OwnedCanvasPlot>,
    text_panels: Vec<TextPanelPlan>,
    guide_panels: Vec<guide_panel::GuidePanelPlan>,
    element_panels: Vec<element_panel::ElementPanelPlan>,
    fixed_panels: Vec<(usize, crate::composition::PlacedContent)>,
    shared_guide: Option<crate::decorations::legend::LegendDrawPlan>,
    shared_guide_placement: Option<GuidePlacement>,
    nested: Vec<Option<NestedCanvasPlan>>,
}

pub(crate) struct NestedCanvasPlan {
    pub(crate) frame: Box<RootFramePlan>,
    pub(crate) outer: PixelRect,
    pub(crate) root_paint: crate::Color,
    pub(crate) content: Box<OwnedCanvasPlan>,
}

struct PreparedCanvasSlotPlacement {
    owner: PanelPath,
    role: PaintRole,
    content: crate::composition::PlacedContent,
}

/// Frozen base views available while the accepted Canvas scene is captured.
pub(crate) struct CapturedSlotPlacementContext<'a> {
    pub(crate) report: &'a crate::layout::LayoutReport,
    pub(crate) panels: &'a [crate::elements::drawn::CapturedPanelProjection],
    pub(crate) projections: Option<&'a crate::elements::drawn::ProjectionIndex>,
    fonts: Option<&'a Arc<crate::font::canonical::FrozenFontRegistry>>,
}

impl<'a> CapturedSlotPlacementContext<'a> {
    pub(crate) fn new(
        report: &'a crate::layout::LayoutReport,
        panels: &'a [crate::elements::drawn::CapturedPanelProjection],
        projections: Option<&'a crate::elements::drawn::ProjectionIndex>,
        fonts: Option<&'a Arc<crate::font::canonical::FrozenFontRegistry>>,
    ) -> Self {
        Self {
            report,
            panels,
            projections,
            fonts,
        }
    }
}

struct ScopedPlacementBase<'a, 'src> {
    scope: CanvasScope<'a, 'src>,
    report: &'a crate::layout::LayoutReport,
    prefix: &'a PanelPath,
    panels: &'a [crate::elements::drawn::CapturedPanelProjection],
    projections: &'a crate::elements::drawn::ProjectionIndex,
    entries: Option<&'a [crate::elements::drawn::DrawnEntry]>,
    fonts: Option<&'a Arc<crate::font::canonical::FrozenFontRegistry>>,
}

impl crate::elements::drawn::PlacementBase for ScopedPlacementBase<'_, '_> {
    fn canonical_panel(&self, panel: &PanelPath) -> Result<PanelPath, Error> {
        self.report.canonical_panel(&self.prefix.prefixed(panel))
    }

    fn project_point(
        &self,
        point: &crate::layout::ProjectedPosition,
        panel: Option<&PanelPath>,
        x_axis: Option<&crate::coordinates::AxisRef>,
        y_axis: Option<&crate::coordinates::AxisRef>,
    ) -> Result<(f64, f64), Error> {
        crate::operation::checkpoint()?;
        let resolve_panel = |panel: Option<&PanelPath>| {
            let canonical = panel.map(|path| self.canonical_panel(path)).transpose()?;
            self.projections.scientific_panel_projection(
                self.panels,
                self.prefix,
                self.scope.level_id(),
                canonical.as_ref(),
            )
        };
        let css = match point {
            crate::layout::ProjectedPosition::Data(position) => {
                resolve_panel(panel)?.project_position_css(position, x_axis, y_axis)?
            }
            crate::layout::ProjectedPosition::Text(position) => {
                let crate::text::position::Position::Coordinates(x, y) = &position.0 else {
                    return Err(Error::Data(
                        "PlacePoint::project does not accept TextPosition::corner; pass explicit TextPosition::new(x, y) coordinates or use PlacePoint::on(RectRef::plot_area(...), Anchor::...)"
                            .into(),
                    ));
                };
                let viewport = self.report.viewport();
                if let (
                    None,
                    crate::text::position::Coordinate::Figure(fx),
                    crate::text::position::Coordinate::Figure(fy),
                ) = (panel, &x.0, &y.0)
                {
                    let css_x = viewport.left() + fx.get() * viewport.width();
                    let css_y = viewport.top() + (1.0 - fy.get()) * viewport.height();
                    if !css_x.is_finite() || !css_y.is_finite() {
                        return Err(Error::Data(
                            "projected placement coordinates are not finite".into(),
                        ));
                    }
                    (css_x, css_y)
                } else {
                    resolve_panel(panel)?
                        .project_text_coordinates_css(x, y, viewport, x_axis, y_axis)?
                }
            }
        };
        crate::operation::checkpoint()?;
        Ok(css)
    }

    fn panel_projection(
        &self,
        path: &PanelPath,
    ) -> Result<&crate::elements::drawn::CapturedPanelProjection, Error> {
        self.projections
            .panel_projection(self.panels, self.prefix, path)
    }

    fn unique_panel(&self) -> Option<&crate::elements::drawn::CapturedPanelProjection> {
        self.projections
            .unique_panel(self.panels, self.scope.level_id())
    }

    fn panel_count(&self) -> usize {
        self.projections.subtree_count(self.scope.level_id())
    }

    fn drawn_element(
        &self,
        reference: &crate::elements::ElementRef,
        panel: Option<&PanelPath>,
    ) -> Result<crate::elements::DrawnElement, Error> {
        let entries = self.entries.ok_or_else(|| {
            Error::Data(
                "composing an ElementRef shorthand requires a native Output base with drawn captures"
                    .into(),
            )
        })?;
        if reference.root_id() != &self.scope.canvas().placements.root_id {
            return Err(crate::elements::ops::stale_ref_error(reference));
        }
        let mounted = reference.clone().with_mounted_identity(
            self.scope.canvas_root_id(),
            self.scope.ancestors(),
            self.prefix,
        );
        crate::elements::drawn::DrawnView::new(self.panels, entries, self.fonts, Some(self.prefix))
            .get(&mounted, panel)
    }

    fn frozen_legend(
        &self,
        legend: &crate::guides::Legend,
    ) -> Result<crate::decorations::legend::FrozenLegend, Error> {
        match legend.source() {
            crate::guides::LegendSource::Shared => Err(Error::Data(
                "editable Canvas slot placement cannot copy Legend::shared(); use Canvas panel routing or compose on a frozen Output"
                    .into(),
            )),
            crate::guides::LegendSource::Panel(path) => Err(Error::Data(
                format!("editable Canvas slot placement cannot copy Legend::from_panel({path:?}); use Canvas panel routing or compose on a frozen Output").into(),
            )),
            crate::guides::LegendSource::Groups(_) => Err(Error::Data(
                "editable Canvas slot placement cannot use a routed legend source".into(),
            )),
        }
    }
}

struct CanvasAttempt {
    frame: Box<RootFramePlan>,
    content: OwnedCanvasPlan,
    root_paint: crate::Color,
    size: Option<crate::layout::RootSize>,
}

#[derive(Clone, Copy)]
struct EmbeddedCanvas {
    dimensions: PlotMeasureDimensions,
}

struct LocalCanvasAttempt {
    attempt: CanvasAttempt,
    dimensions: PlotMeasureDimensions,
    child_owners: Vec<(usize, PixelRect)>,
}

#[derive(Clone, Copy)]
struct SharedTrialMarks {
    measured: usize,
    insets: usize,
    child_plans: u64,
    height: u64,
}

struct ActiveSharedTrial {
    checkpoint: crate::layout::kernel::TrialCheckpoint,
    choice: (crate::guides::LegendPosition, bool),
    marks: SharedTrialMarks,
}

struct PendingSharedLayout {
    owner: crate::layout::ComponentAddress,
    edge_index: usize,
    compact: bool,
    compact_changes: bool,
    first_miss: Option<FitFailure>,
    active: Option<ActiveSharedTrial>,
}

impl PendingSharedLayout {
    fn new(owner: crate::layout::ComponentAddress) -> Self {
        Self {
            owner,
            edge_index: 0,
            compact: false,
            compact_changes: true,
            first_miss: None,
            active: None,
        }
    }
}

struct PendingCanvasLayout<'a, 'src> {
    scope: CanvasScope<'a, 'src>,
    measurement: RootAssignment,
    initial_frame: Box<RootFramePlan>,
    body_probes: Vec<Option<Arc<crate::spec::PlotRenderResult>>>,
    content_sizing: bool,
    embedded: Option<EmbeddedCanvas>,
    entry_measured_mark: usize,
    entry_inset_mark: usize,
    entry_child_plans_mark: u64,
    entry_height_mark: u64,
    started: bool,
    attempt: Option<CanvasAttempt>,
    dimensions: Option<PlotMeasureDimensions>,
    child_owners: Vec<(usize, PixelRect)>,
    next_child: usize,
    nested: Vec<Option<NestedCanvasPlan>>,
    shared: Option<PendingSharedLayout>,
    parity_sensitive: u8,
}

impl<'a, 'src> PendingCanvasLayout<'a, 'src> {
    #[expect(
        clippy::too_many_arguments,
        reason = "one iterative Canvas level retains its layout assignment, initial frame and rollback marks"
    )]
    fn new(
        scope: CanvasScope<'a, 'src>,
        measurement: RootAssignment,
        initial_frame: &RootFramePlan,
        body_probes: Vec<Option<Arc<crate::spec::PlotRenderResult>>>,
        content_sizing: bool,
        embedded: Option<EmbeddedCanvas>,
        entry_measured_mark: usize,
        entry_inset_mark: usize,
        entry_child_plans_mark: u64,
        entry_height_mark: u64,
    ) -> Self {
        let shared = scope
            .canvas_topology()
            .shared_guide
            .as_ref()
            .map(|slot| PendingSharedLayout::new(slot.owner.clone()));
        Self {
            scope,
            measurement,
            initial_frame: Box::new(initial_frame.clone()),
            body_probes,
            content_sizing,
            embedded,
            entry_measured_mark,
            entry_inset_mark,
            entry_child_plans_mark,
            entry_height_mark,
            started: false,
            attempt: None,
            dimensions: None,
            child_owners: Vec::new(),
            next_child: 0,
            nested: Vec::new(),
            shared,
            parity_sensitive: 0,
        }
    }

    fn reset_attempt(&mut self) {
        self.started = false;
        self.attempt = None;
        self.dimensions = None;
        self.child_owners.clear();
        self.next_child = 0;
        self.nested.clear();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SharedScalarKey {
    quanta: i64,
    phase: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SharedAxisKey {
    span: i64,
    low_phase: u64,
    high_phase: u64,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct SharedContextKey {
    owner: crate::layout::ComponentAddress,
    content_sizing: bool,
    x: SharedAxisKey,
    y: SharedAxisKey,
    insets: [SharedScalarKey; 4],
    padding: [SharedScalarKey; 4],
    measurement_size: crate::layout::RootSize,
    dimensions: Option<(crate::layout::RootSize, Option<crate::layout::RootSize>)>,
}

#[derive(Clone)]
struct SharedFailureCacheEntry {
    failure: FitFailure,
    parity_mask: u8,
    origin_bits: u8,
}

struct SharedContext {
    key: SharedContextKey,
    origin_bits: u8,
}

#[expect(
    clippy::cast_precision_loss,
    reason = "root-bounded spatial quanta are exactly representable in binary64"
)]
fn spatial_phase(value: f64, quanta: i64) -> u64 {
    let residual = value * 1024.0 - quanta as f64;
    let bits = residual.to_bits();
    if bits == 0 || bits == (1_u64 << 63) {
        0
    } else {
        bits
    }
}

fn shared_scalar_key(value: f64) -> Result<SharedScalarKey, Error> {
    let quanta = crate::layout::kernel::nearest_spatial_quanta(value)?;
    Ok(SharedScalarKey {
        quanta,
        phase: spatial_phase(value, quanta),
    })
}

fn shared_axis_key(low: f64, high: f64) -> Result<SharedAxisKey, Error> {
    let low_quanta = crate::layout::kernel::nearest_spatial_quanta(low)?;
    let high_quanta = crate::layout::kernel::nearest_spatial_quanta(high)?;
    let span = high_quanta
        .checked_sub(low_quanta)
        .ok_or_else(|| Error::Render("Canvas shared guide constraint span overflowed".into()))?;
    Ok(SharedAxisKey {
        span,
        low_phase: spatial_phase(low, low_quanta),
        high_phase: spatial_phase(high, high_quanta),
    })
}

fn shared_context(
    owner: &crate::layout::ComponentAddress,
    frame: &RootFramePlan,
    content_sizing: bool,
    measurement_size: crate::layout::RootSize,
    embedded: Option<EmbeddedCanvas>,
) -> Result<SharedContext, Error> {
    let panel = frame.panel_box;
    let origin_bits = u8::from(crate::layout::kernel::nearest_spatial_quanta(panel.x0)? & 1 != 0)
        | (u8::from(crate::layout::kernel::nearest_spatial_quanta(panel.y0)? & 1 != 0) << 1);
    Ok(SharedContext {
        key: SharedContextKey {
            owner: owner.clone(),
            content_sizing,
            x: shared_axis_key(panel.x0, panel.x1)?,
            y: shared_axis_key(panel.y0, panel.y1)?,
            insets: [
                shared_scalar_key(frame.insets.left)?,
                shared_scalar_key(frame.insets.right)?,
                shared_scalar_key(frame.insets.bottom)?,
                shared_scalar_key(frame.insets.top)?,
            ],
            padding: [
                shared_scalar_key(frame.root_padding[0])?,
                shared_scalar_key(frame.root_padding[1])?,
                shared_scalar_key(frame.root_padding[2])?,
                shared_scalar_key(frame.root_padding[3])?,
            ],
            measurement_size,
            dimensions: embedded
                .map(|value| (value.dimensions.canvas, value.dimensions.output_override)),
        },
        origin_bits,
    })
}

fn cached_shared_failure(
    cache: &std::collections::HashMap<SharedContextKey, SharedFailureCacheEntry>,
    context: &SharedContext,
) -> Option<SharedFailureCacheEntry> {
    let entry = cache.get(&context.key)?;
    ((entry.origin_bits & entry.parity_mask) == (context.origin_bits & entry.parity_mask))
        .then(|| entry.clone())
}

impl OwnedCanvasPlan {
    pub(crate) fn visit_plots(
        &self,
        visit: &mut dyn FnMut(
            usize,
            &crate::decorations::plan::MeasuredPlotPlan,
        ) -> Result<(), Error>,
    ) -> Result<(), Error> {
        for plot in &self.plots {
            visit(self.level_id, plot.plot.as_ref())?;
        }
        for nested in self.nested.iter().flatten() {
            nested.content.visit_plots(visit)?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) enum PanelIntrinsics {
    Text(text_panel::TextPanelIntrinsics),
    Axis(axis::AxisIntrinsics),
    Element(element_panel::ElementPanelIntrinsics),
}

struct PreparedCanvasInteriors {
    topology: PreparedCanvasTopology,
    borrowed_axes: Vec<usize>,
    grid_plots: Vec<usize>,
    inset_parents: Vec<crate::orchestrator::registration::PlotOccurrenceId>,
}

pub(crate) struct PreparedCanvasLevel<'src> {
    pub(crate) id: usize,
    pub(crate) canvas: &'src Canvas,
    pub(crate) prefix_path: crate::layout::PanelPath,
    pub(crate) prefix_address: crate::layout::ComponentAddress,
    pub(crate) ancestors: crate::elements::AncestorChain,
    pub(crate) theme: crate::theme::ResolvedTheme,
    pub(crate) composition: PreparedComposition,
    pub(crate) children: Vec<Option<usize>>,
    pub(crate) panels: Vec<Option<PanelIntrinsics>>,
    pub(crate) prose: Vec<(
        crate::orchestrator::registration::PlotOccurrenceId,
        crate::decorations::title_block::plan::RootTitleBlockIntrinsics,
    )>,
    pub(crate) root_text: crate::decorations::title_block::plan::RootTitleBlockIntrinsics,
}

impl PreparedCanvasLevel<'_> {
    pub(crate) fn topology(&self) -> &PreparedCanvasTopology {
        let PreparedComposition::Canvas(topology) = &self.composition else {
            unreachable!("nested Canvas topology")
        };
        topology
    }
}

/// Borrowed view of the Canvas level currently being prepared, measured, or painted.
#[derive(Clone, Copy)]
pub(crate) struct CanvasScope<'a, 'src> {
    pub(crate) root: &'a Root<'src>,
    pub(crate) level: Option<&'a PreparedCanvasLevel<'src>>,
}

impl<'src> std::ops::Deref for CanvasScope<'_, 'src> {
    type Target = Root<'src>;
    fn deref(&self) -> &Self::Target {
        self.root
    }
}

impl<'a, 'src> CanvasScope<'a, 'src> {
    pub(crate) fn root(root: &'a Root<'src>) -> Self {
        Self { root, level: None }
    }

    pub(crate) fn is_root_level(self) -> bool {
        self.level.is_none()
    }

    pub(crate) fn canvas(self) -> &'src Canvas {
        match self.level {
            Some(level) => level.canvas,
            None => match self.root.source {
                RootSource::Canvas(canvas) => canvas,
                RootSource::Plot(_) => unreachable!("Canvas scope on a Plot root"),
            },
        }
    }

    pub(crate) fn canvas_root_id(self) -> &'a crate::data::InstanceId {
        match self.root.source {
            RootSource::Canvas(canvas) => &canvas.placements.root_id,
            RootSource::Plot(_) => unreachable!("Canvas scope on a Plot root"),
        }
    }

    pub(crate) fn ancestors(self) -> &'a crate::elements::AncestorChain {
        match self.level {
            Some(level) => &level.ancestors,
            None => &crate::elements::AncestorChain::EMPTY,
        }
    }

    pub(crate) fn theme(self) -> &'a crate::theme::ResolvedTheme {
        match self.level {
            Some(level) => &level.theme,
            None => &self.root.root_appearance,
        }
    }

    pub(crate) fn request(self) -> crate::text::TextRequestContext<'a, 'src> {
        crate::text::TextRequestContext::new(self.theme(), &self.root.text)
    }

    pub(crate) fn operation(self) -> &'a crate::font::canonical::OperationContext {
        &self.root.operation
    }

    pub(crate) fn level_id(self) -> usize {
        self.level.map_or(0, |level| level.id)
    }

    pub(crate) fn prefix_path(self) -> crate::layout::PanelPath {
        match self.level {
            Some(level) => level.prefix_path.clone(),
            None => crate::layout::PanelPath::root(),
        }
    }

    pub(crate) fn prefix_address(self) -> crate::layout::ComponentAddress {
        match self.level {
            Some(level) => level.prefix_address.clone(),
            None => crate::layout::ComponentAddress::root(),
        }
    }

    pub(crate) fn composition(self) -> &'a PreparedComposition {
        match self.level {
            Some(level) => &level.composition,
            None => &self.root.composition,
        }
    }

    pub(crate) fn canvas_topology(self) -> &'a PreparedCanvasTopology {
        match self.level {
            Some(level) => level.topology(),
            None => self.root.canvas_topology(),
        }
    }

    pub(crate) fn canvas_panels(self) -> &'a [Option<PanelIntrinsics>] {
        match self.level {
            Some(level) => &level.panels,
            None => self.root.canvas_panels(),
        }
    }

    pub(crate) fn canvas_prose(
        self,
        id: &crate::orchestrator::registration::PlotOccurrenceId,
    ) -> crate::decorations::title_block::plan::RootTitleBlockIntrinsics {
        match self.level {
            Some(level) => {
                level
                    .prose
                    .iter()
                    .find(|(found, _)| found == id)
                    .expect("configured Canvas Plot text intrinsics")
                    .1
            }
            None => self.root.canvas_prose(id),
        }
    }

    pub(crate) fn root_text(
        self,
    ) -> &'a crate::decorations::title_block::plan::RootTitleBlockIntrinsics {
        match self.level {
            Some(level) => &level.root_text,
            None => &self.root.root_text,
        }
    }

    pub(crate) fn canvas_plot(
        self,
        index: usize,
    ) -> Option<&'a crate::orchestrator::registration::PlotRegistration<'src>> {
        plot_at(&self.root.plots, &self.canvas_topology().slots, index)
    }

    pub(crate) fn canvas_guide(
        self,
    ) -> Option<&'a std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>> {
        self.canvas_topology()
            .shared_guide
            .as_ref()
            .map(|slot| &slot.descriptor)
    }

    pub(crate) fn plot_assignment_factory<'v>(
        self,
        root: &'v crate::orchestrator::assignment::RootAssignment,
        plot_id: &crate::orchestrator::registration::PlotOccurrenceId,
    ) -> Result<crate::orchestrator::assignment::PlotMeasureAssignmentFactory<'v, 'src>, Error>
    where
        'a: 'v,
    {
        Ok(
            crate::orchestrator::assignment::PlotMeasureAssignmentFactory {
                issuer: self.root.assignment_factory(),
                root,
                registered: self.root.plot(plot_id)?,
                text: &self.root.text,
                canvas: Some(self.canvas()),
                operation: &self.root.operation,
                intrinsic: self.root.plot_intrinsic(plot_id)?,
                registrations: &self.root.plots,
                composition: self.composition(),
            },
        )
    }

    pub(crate) fn child_level(self, index: usize) -> Option<&'a PreparedCanvasLevel<'src>> {
        let id = match self.level {
            Some(level) => level.children.get(index).copied().flatten(),
            None => self.root.canvas_children.get(index).copied().flatten(),
        }?;
        self.root.nested_canvases.get(id)
    }

    pub(crate) fn has_children(self) -> bool {
        match self.level {
            Some(level) => level.children.iter().any(Option::is_some),
            None => self.root.canvas_children.iter().any(Option::is_some),
        }
    }

    pub(crate) fn child_scope(self, index: usize) -> Option<CanvasScope<'a, 'src>> {
        self.child_level(index).map(|level| CanvasScope {
            root: self.root,
            level: Some(level),
        })
    }

    pub(crate) fn owner_path(self, index: usize) -> crate::layout::PanelPath {
        self.canvas()
            .placements
            .owner_path_prefixed(&self.prefix_path(), index)
    }

    pub(crate) fn owner_address(
        self,
        index: usize,
    ) -> Result<crate::layout::ComponentAddress, Error> {
        self.canvas()
            .placements
            .owner_address_prefixed(&self.prefix_address(), index)
    }

    pub(crate) fn owner_container_address(
        self,
        index: usize,
    ) -> Result<crate::layout::ComponentAddress, Error> {
        self.canvas()
            .placements
            .owner_container_address_prefixed(&self.prefix_address(), index)
    }

    pub(crate) fn grid_address(self) -> Result<crate::layout::ComponentAddress, Error> {
        self.prefix_address()
            .child(crate::layout::AddressRole::CanvasGrid, 0)
    }

    pub(crate) fn guide_panel(
        self,
        index: usize,
    ) -> Option<(
        &'a guide_panel::GuidePanel,
        crate::text::TextRequestContext<'a, 'src>,
    )> {
        let CanvasAnchor::Guide(panel) = self.canvas_topology().slots[index].as_ref()? else {
            return None;
        };
        let theme = panel
            .source_slot
            .map_or(self.theme(), |slot| &self.root.plots[slot].appearance);
        Some((
            panel,
            crate::text::TextRequestContext::new(theme, &self.root.text),
        ))
    }

    pub(crate) fn canvas_guide_use(
        self,
        index: usize,
        plot: &crate::orchestrator::registration::PlotRegistration<'_>,
    ) -> crate::decorations::legend::discrete::scoped::GuideUse {
        let routes = &self.canvas_topology().legend_routes;
        match plot.policy.discrete_guide_use {
            crate::decorations::legend::discrete::scoped::GuideUse::Local
                if routes.claimed_plots.contains(&index) =>
            {
                crate::decorations::legend::discrete::scoped::GuideUse::SharedSuppressed
            }
            use_kind => use_kind,
        }
    }

    pub(crate) fn consumed_guide_dependencies(
        self,
        index: usize,
        width: f64,
        shared_allocation: Option<crate::decorations::legend::discrete::scoped::GuideAllocation>,
        round: &crate::layout::kernel::FeedbackRound,
    ) -> Result<Vec<crate::decorations::legend::discrete::scoped::ConsumedGuideDependency>, Error>
    {
        use crate::decorations::legend::discrete::scoped::{
            ConsumedGuideDependency, DependencyUse,
        };
        let group_index = self
            .canvas_topology()
            .x_group_index_by_slot
            .get(&index)
            .copied();
        let count = usize::from(group_index.is_some())
            .checked_add(usize::from(shared_allocation.is_some()))
            .ok_or_else(|| Error::Render("Canvas dependency count overflowed".into()))?;
        let mut dependencies = Vec::new();
        crate::layout::fit::reserve(&mut dependencies, count, "Canvas consumed dependencies")?;
        let prefix = self.prefix_address();
        if let Some(group_index) = group_index {
            let owner = prefix
                .child(crate::layout::AddressRole::CanvasGrid, 0)?
                .child(
                    crate::layout::AddressRole::CanvasRangeGroup,
                    u32::try_from(group_index)
                        .map_err(|_| Error::Render("Canvas group address overflowed".into()))?,
                )?;
            dependencies.push(ConsumedGuideDependency::new(
                owner,
                DependencyUse::AllocationOnly,
                crate::decorations::legend::discrete::scoped::GuideAllocation::width(width)?,
                round,
            )?);
        }
        if let Some(allocation) = shared_allocation {
            dependencies.push(ConsumedGuideDependency::new(
                prefix.child(crate::layout::AddressRole::CanvasSharedLegend, 0)?,
                DependencyUse::AllocationOnly,
                allocation,
                round,
            )?);
        }
        Ok(dependencies)
    }
}

impl Root<'_> {
    fn canvas_topology(&self) -> &PreparedCanvasTopology {
        let PreparedComposition::Canvas(topology) = &self.composition else {
            unreachable!("Canvas root topology")
        };
        topology
    }

    fn canvas_panels(&self) -> &[Option<PanelIntrinsics>] {
        let CompositionIntrinsics::Canvas { panels, .. } = &self.composition_intrinsics else {
            unreachable!("Canvas panel intrinsics")
        };
        panels
    }

    fn canvas_prose(
        &self,
        id: &PlotOccurrenceId,
    ) -> crate::decorations::title_block::plan::RootTitleBlockIntrinsics {
        let CompositionIntrinsics::Canvas { prose, .. } = &self.composition_intrinsics else {
            unreachable!("Canvas prose intrinsics")
        };
        prose
            .iter()
            .find(|(found, _)| found == id)
            .expect("configured Canvas Plot text intrinsics")
            .1
    }
}

fn plot_at<'v, 'src>(
    plots: &'v [crate::orchestrator::registration::PlotRegistration<'src>],
    slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
    index: usize,
) -> Option<&'v crate::orchestrator::registration::PlotRegistration<'src>> {
    match slots[index].as_ref()? {
        CanvasAnchor::Plot(id) => Some(&plots[id.slot]),
        CanvasAnchor::Axis(_)
        | CanvasAnchor::DormantLegend
        | CanvasAnchor::Guide(_)
        | CanvasAnchor::Text
        | CanvasAnchor::Element
        | CanvasAnchor::Fixed => None,
    }
}

struct CanvasNodeMeta<'src> {
    canvas: &'src Canvas,
    effective_theme: Option<&'src Theme>,
    prefix_path: crate::layout::PanelPath,
    prefix_address: crate::layout::ComponentAddress,
    ancestors: crate::elements::AncestorChain,
    children: Vec<Option<usize>>,
}

fn collect_canvas_nodes<'src>(root: &'src Canvas) -> Result<Vec<CanvasNodeMeta<'src>>, Error> {
    let mut nodes = Vec::new();
    crate::layout::fit::reserve(&mut nodes, 1, "Canvas nested levels")?;
    nodes.push(CanvasNodeMeta {
        canvas: root,
        effective_theme: root.get_theme().or(root.get_default_theme()),
        prefix_path: crate::layout::PanelPath::root(),
        prefix_address: crate::layout::ComponentAddress::root(),
        ancestors: crate::elements::AncestorChain::EMPTY,
        children: Vec::new(),
    });
    let mut cursor = 0usize;
    while cursor < nodes.len() {
        let (canvas, parent_theme, prefix_path, prefix_address, ancestors) = {
            let node = &nodes[cursor];
            (
                node.canvas,
                node.effective_theme,
                node.prefix_path.clone(),
                node.prefix_address.clone(),
                node.ancestors.clone(),
            )
        };
        let len = canvas.placements.len();
        let mut found: Vec<
            Option<(
                &'src Canvas,
                crate::layout::PanelPath,
                crate::layout::ComponentAddress,
                crate::data::InstanceId,
            )>,
        > = Vec::new();
        crate::layout::fit::reserve(&mut found, len, "Canvas nested child slots")?;
        for index in 0..len {
            if let Some(child) = canvas.placements.canvas(index) {
                let path = canvas.placements.owner_path_prefixed(&prefix_path, index);
                let address = canvas
                    .placements
                    .owner_address_prefixed(&prefix_address, index)?;
                let owner_id = canvas
                    .placements
                    .owner_identity(index)
                    .expect("configured nested Canvas owner identity")
                    .clone();
                found.push(Some((child, path, address, owner_id)));
            } else {
                found.push(None);
            }
        }
        let mut children = Vec::new();
        let has_children = found.iter().any(Option::is_some);
        if has_children {
            crate::layout::fit::reserve(&mut children, len, "Canvas nested children")?;
            for entry in found {
                crate::operation::check()?;
                if let Some((child, path, address, owner_id)) = entry {
                    let id = nodes.len();
                    crate::layout::fit::reserve(&mut nodes, 1, "Canvas nested levels")?;
                    let mut child_ancestor_ids = Vec::new();
                    crate::data::source::reserve_source(
                        &mut child_ancestor_ids,
                        ancestors.as_slice().len() + 1,
                    )?;
                    child_ancestor_ids.extend_from_slice(ancestors.as_slice());
                    child_ancestor_ids.push(owner_id);
                    nodes.push(CanvasNodeMeta {
                        canvas: child,
                        effective_theme: child.get_theme().or(parent_theme),
                        prefix_path: path,
                        prefix_address: address,
                        ancestors: crate::elements::AncestorChain::from_slice(&child_ancestor_ids),
                        children: Vec::new(),
                    });
                    children.push(Some(id));
                } else {
                    children.push(None);
                }
            }
        }
        nodes[cursor].children = children;
        cursor += 1;
    }
    Ok(nodes)
}

fn nested_child_ids(children: &[Option<usize>]) -> Vec<Option<usize>> {
    if children.iter().all(Option::is_none) {
        return Vec::new();
    }
    children
        .iter()
        .map(|child| child.and_then(|id| id.checked_sub(1)))
        .collect()
}

fn resolve_appearances(
    root: Option<&crate::theme::Theme>,
    placements: &placement::Placements,
    guide_layouts: &[Option<crate::text::TextLayout>; 3],
) -> Result<(ResolvedTheme, Vec<Option<ResolvedTheme>>), Error> {
    let mut root = match root {
        Some(theme) => theme.resolve(),
        None => Theme::publication().resolve(),
    }?;
    root.text_layouts.guide.clone_from(guide_layouts);
    let plots = placements
        .plots()
        .map(|plot| {
            plot.map(|plot| {
                let mut theme = match plot.theme_spec() {
                    None => root.clone(),
                    Some(theme) => {
                        let mut theme = theme.resolve()?;
                        theme.canvas_surface_override = Some(root.surfaces.canvas_root);
                        theme
                    }
                };
                theme.text_layouts = plot.text_layouts().clone();
                theme.apply_text_defaults(plot.kind());
                Ok(theme)
            })
            .transpose()
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok((root, plots))
}

struct CanvasHeaderPlan {
    request: crate::Text,
    text: crate::render::backend::PlacedText,
    bounds: PixelRect,
    role: crate::layout::LayoutRole,
    // Reports identify declarations by ordinal; text queries use the
    // same track anchor as the Canvas getters.
    declaration: usize,
    start: usize,
}

/// Categorical tick-label policy for composed canvas grids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasCategoryLabels {
    /// Render categorical tick labels in every panel.
    #[default]
    EveryPlot,
    /// Render categorical tick labels only in the first column of each row.
    FirstColumnPerRow,
}

#[derive(Debug, Clone)]
struct CanvasHeader {
    start: usize,
    span: usize,
    text: crate::Text,
}

pub(crate) struct TextPanelPlan {
    pub(crate) anchor: usize,
    pub(crate) layer: String,
    pub(crate) cell: PixelRect,
    pub(crate) title: Option<PlacedRow>,
    pub(crate) body: PlacedRow,
}

pub(crate) type PlacedRow = (
    crate::layout::TextBlock,
    crate::render::backend::PlannedTextPlacement,
);

/// Borrowed authored Canvas prose roles. Even an explicitly empty title owns
/// its own row; bare text has no title row.
#[derive(Clone, Copy)]
pub(crate) struct PanelProseRef<'a> {
    pub(crate) title: Option<&'a crate::Text>,
    pub(crate) body: &'a crate::Text,
}

/// Authored Canvas roles. Even an explicitly empty title owns its own row.
#[derive(Clone)]
pub(crate) struct PanelProse {
    title: Option<crate::Text>,
    body: crate::Text,
}

impl From<TextPanel> for PanelProse {
    fn from(panel: TextPanel) -> Self {
        Self {
            title: Some(panel.title),
            body: panel.body,
        }
    }
}

impl PanelProse {
    pub(crate) fn body_only(body: crate::Text) -> crate::Result<Self> {
        body.validate_content("text panel body")?;
        Ok(Self { title: None, body })
    }

    pub(crate) fn as_ref(&self) -> PanelProseRef<'_> {
        PanelProseRef {
            title: self.title.as_ref(),
            body: &self.body,
        }
    }

    pub(crate) fn validate_recipe_text(&self) -> crate::Result<()> {
        if let Some(title) = &self.title {
            title.validate_recipe_text("text panel title")?;
        }
        self.body.validate_recipe_text("text panel body")
    }
}

impl<'a> PanelProseRef<'a> {
    pub(crate) fn from_parts(title: Option<&'a crate::Text>, body: &'a crate::Text) -> Self {
        Self { title, body }
    }
}

/// Validated two-part prose content for one composed-canvas grid cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPanel {
    title: crate::Text,
    body: crate::Text,
}

impl TextPanel {
    /// Construct a text panel, retaining verbatim title/body and mandatory breaks.
    pub fn new(title: impl Into<crate::Text>, body: impl Into<crate::Text>) -> Result<Self, Error> {
        let title = title.into();
        let body = body.into();
        title.validate_content("text panel title")?;
        body.validate_content("text panel body")?;
        Ok(Self { title, body })
    }

    /// Borrow the complete title declaration.
    pub const fn get_title(&self) -> &crate::Text {
        &self.title
    }

    /// Borrow the complete body declaration.
    pub const fn get_body(&self) -> &crate::Text {
        &self.body
    }

    /// Panel title rendered above the body.
    #[must_use]
    pub fn title(&self) -> &str {
        self.title.as_str()
    }

    /// Panel body rendered with deterministic wrapping.
    #[must_use]
    pub fn body(&self) -> &str {
        self.body.as_str()
    }
}

fn minimum_text_size(appearance: crate::text::TextAppearance<'_>) -> Result<f64, Error> {
    let preferred = appearance.theme.get_font_size();
    match appearance.layout.and_then(crate::text::TextLayout::get_fit) {
        Some(fit) if !appearance.hidden() => Ok(fit.bounds(preferred)?.0),
        _ => Ok(preferred),
    }
}

fn canvas_header(
    start: usize,
    span: usize,
    text: crate::Text,
    limit: usize,
    role: &str,
) -> Result<CanvasHeader, Error> {
    if span == 0 || start.checked_add(span).is_none_or(|end| end > limit) {
        return Err(Error::Data(
            format!(
                "canvas {role} header range {start}..{} is outside 0..{limit}",
                start.saturating_add(span)
            )
            .into(),
        ));
    }
    text.validate_content(&format!("canvas {role} header"))?;
    Ok(CanvasHeader { start, span, text })
}

fn validate_header_overlap(
    headers: &[CanvasHeader],
    candidate: &CanvasHeader,
    role: &str,
) -> Result<(), Error> {
    let end = candidate.start + candidate.span;
    if headers.iter().any(|header| {
        let other_end = header.start + header.span;
        candidate.start < other_end && header.start < end
    }) {
        return Err(Error::Data(
            format!("canvas {role} headers must not overlap").into(),
        ));
    }
    Ok(())
}

/// Sparse per-axis track declarations shared across Canvas clones until edited.
#[derive(Clone, Default)]
pub(crate) struct TrackDeclarations {
    entries: Option<Arc<Vec<(usize, crate::layout::TrackSize)>>>,
}

impl TrackDeclarations {
    const fn empty() -> Self {
        Self { entries: None }
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.entries.is_none()
    }

    pub(crate) fn entries(&self) -> &[(usize, crate::layout::TrackSize)] {
        self.entries.as_deref().map_or(&[], Vec::as_slice)
    }

    fn get(&self, index: usize) -> Option<crate::layout::TrackSize> {
        let entries = self.entries.as_deref()?;
        let position = entries
            .binary_search_by_key(&index, |&(entry, _)| entry)
            .ok()?;
        Some(entries[position].1)
    }

    fn unique(
        &mut self,
        owner: &str,
    ) -> Result<&mut Vec<(usize, crate::layout::TrackSize)>, Error> {
        let slot = self
            .entries
            .as_mut()
            .ok_or_else(|| Error::Render(format!("{owner}: missing declaration storage").into()))?;
        if Arc::strong_count(slot) != 1 {
            let source = slot.as_ref();
            let mut copy = Vec::new();
            crate::layout::fit::reserve(&mut copy, source.len(), owner)?;
            copy.extend_from_slice(source);
            *slot = Arc::new(copy);
        }
        Arc::get_mut(slot)
            .ok_or_else(|| Error::Render(format!("{owner}: shared declaration storage").into()))
    }

    fn declare(
        &mut self,
        index: usize,
        size: crate::layout::TrackSize,
        owner: &str,
    ) -> Result<(), Error> {
        crate::operation::check()?;
        if self.entries.is_none() {
            let mut entries = Vec::new();
            crate::layout::fit::reserve(&mut entries, 1, owner)?;
            entries.push((index, size));
            self.entries = Some(Arc::new(entries));
            return Ok(());
        }
        let entries = self.unique(owner)?;
        match entries.binary_search_by_key(&index, |&(entry, _)| entry) {
            Ok(position) => entries[position].1 = size,
            Err(position) => {
                crate::layout::fit::reserve_growth(entries, 1, owner)?;
                entries.insert(position, (index, size));
            }
        }
        Ok(())
    }

    fn clear(&mut self, index: usize, owner: &str) -> Result<(), Error> {
        if self.get(index).is_none() {
            return Ok(());
        }
        if self
            .entries
            .as_deref()
            .is_some_and(|entries| entries.len() == 1)
        {
            self.entries = None;
            return Ok(());
        }
        let entries = self.unique(owner)?;
        if let Ok(position) = entries.binary_search_by_key(&index, |&(entry, _)| entry) {
            entries.remove(position);
        }
        if entries.is_empty() {
            self.entries = None;
        }
        Ok(())
    }
}

/// A typed grid of independently configured charts rendered on one canvas.
///
/// Canvas owns one root theme, which defaults to [`Theme::publication`]. Plots
/// without an explicit theme inherit that root. Dimensions are derived from
/// content unless [`Self::width`], [`Self::max_width`] or [`Self::size`] replaces
/// the sizing request. Clones share immutable placements until a placement edit
/// separates them. Terminal exports borrow the configuration and render a fresh
/// scene per call.
#[derive(Clone)]
pub struct Canvas {
    guide_text_layouts: [Option<crate::text::TextLayout>; 3],
    rows: usize,
    columns: usize,
    row_tracks: TrackDeclarations,
    column_tracks: TrackDeclarations,
    x_cuts: Vec<crate::layout::PositionComponent>,
    y_cuts: Vec<crate::layout::PositionComponent>,
    placements: Arc<placement::Placements>,
    slot_placements: Arc<Vec<crate::composition::Placement>>,
    theme: Option<Arc<Theme>>,
    default_theme: Option<Arc<Theme>>,
    legend_policy: CanvasLegendPolicy,
    legend_composition: LegendComposition,
    legend_content: crate::guides::LegendContent,
    root_size: crate::layout::RootRequest,
    title: crate::Text,
    subtitle: crate::Text,
    // Parent defaults apply only to embedded Plot prose, never Canvas root headings.
    pub(crate) panel_title_alignment: Option<crate::text::TextAlignment>,
    pub(crate) panel_subtitle_alignment: Option<crate::text::TextAlignment>,
    caption: crate::Text,
    labels: Option<Labels>,
    category_labels: CanvasCategoryLabels,
    column_headers: Vec<CanvasHeader>,
    row_headers: Vec<CanvasHeader>,
    row_titles: Vec<CanvasHeader>,
    range_groups: Arc<CanvasRangeGroups>,
    scale_groups: Vec<crate::scales::ScaleGroup>,
    alignments: Option<Arc<Vec<AlignmentGroup>>>,
}

struct SharedTickGroupSpec {
    axis: AxisRef,
    ordinal: usize,
    members: Vec<PlotOccurrenceId>,
    policy: crate::orchestrator::shared_ticks::SharedTickPolicy,
}

struct ReconciledYRangeGroup {
    members: Vec<PlotOccurrenceId>,
    tick_members: Option<Vec<PlotOccurrenceId>>,
    tick_policy: Option<crate::orchestrator::shared_ticks::SharedTickPolicy>,
}

struct ReconciledCanvasRanges {
    y_range_groups: Vec<Vec<PlotOccurrenceId>>,
    x_tick_groups: Vec<SharedTickGroupSpec>,
    y_tick_groups: Vec<SharedTickGroupSpec>,
    secondary_tick_groups: Vec<SharedTickGroupSpec>,
    secondary_ranges: crate::orchestrator::root::CanvasSecondaryRangeTable,
}

fn reserve_canvas_range_map<K, V>(
    map: &mut std::collections::HashMap<K, V>,
    additional: usize,
    owner: &str,
) -> Result<(), Error>
where
    K: Eq + std::hash::Hash,
{
    crate::operation::check()?;
    map.try_reserve(additional)
        .map_err(|error| Error::Render(format!("{owner}: {error}").into()))
}

type CanvasRangeGroupMemberSet = std::collections::HashSet<usize>;
type CanvasExtraRangeGroupMemberMap = std::collections::HashMap<AxisRef, CanvasRangeGroupMemberSet>;

#[derive(Default)]
struct CanvasRangeGroups {
    x_groups: Vec<Vec<usize>>,
    x_shares: Vec<crate::scales::RangeShare>,
    extra_groups: Vec<(AxisRef, crate::scales::RangeShare, Vec<usize>)>,
    x_members: CanvasRangeGroupMemberSet,
    extra_members: CanvasExtraRangeGroupMemberMap,
}

fn reserve_canvas_range_group_members(
    members: &mut CanvasRangeGroupMemberSet,
    additional: usize,
    owner: &str,
) -> Result<(), Error> {
    crate::operation::check()?;
    members
        .try_reserve(additional)
        .map_err(|error| Error::Render(format!("{owner}: {error}").into()))
}

#[expect(
    clippy::too_many_lines,
    reason = "fallible COW copy keeps declarations and indexes together while optionally omitting one cleared axis"
)]
fn copy_canvas_range_groups(
    source: &CanvasRangeGroups,
    omit_axis: Option<&AxisRef>,
) -> Result<CanvasRangeGroups, Error> {
    let keep_extra_axis = |axis: &AxisRef| match omit_axis {
        Some(omit) => omit != axis,
        None => true,
    };
    let omit_x = omit_axis.is_some_and(|axis| *axis == AxisRef::X);
    let mut x_groups = Vec::new();
    let mut x_shares = Vec::new();
    let mut x_members = CanvasRangeGroupMemberSet::new();
    if !omit_x {
        crate::layout::fit::reserve(
            &mut x_groups,
            source.x_groups.len(),
            "Canvas x range group copy",
        )?;
        for group in &source.x_groups {
            crate::operation::check()?;
            let mut copied = Vec::new();
            crate::layout::fit::reserve(
                &mut copied,
                group.len(),
                "Canvas x range group member copy",
            )?;
            for &member in group {
                crate::operation::check()?;
                copied.push(member);
            }
            x_groups.push(copied);
        }
        crate::layout::fit::reserve(
            &mut x_shares,
            source.x_shares.len(),
            "Canvas x range share copy",
        )?;
        for &share in &source.x_shares {
            crate::operation::check()?;
            x_shares.push(share);
        }
        reserve_canvas_range_group_members(
            &mut x_members,
            source.x_members.len(),
            "Canvas x range group index copy",
        )?;
        for &member in &source.x_members {
            crate::operation::check()?;
            x_members.insert(member);
        }
    }
    let mut extra_group_count = 0usize;
    for (axis, _, _) in &source.extra_groups {
        if keep_extra_axis(axis) {
            extra_group_count = extra_group_count.checked_add(1).ok_or_else(|| {
                Error::Render("Canvas extra range group copy count overflow".into())
            })?;
        }
    }
    let mut extra_groups = Vec::new();
    crate::layout::fit::reserve(
        &mut extra_groups,
        extra_group_count,
        "Canvas extra range group copy",
    )?;
    for (axis, share, group) in &source.extra_groups {
        if !keep_extra_axis(axis) {
            continue;
        }
        crate::operation::check()?;
        let mut copied = Vec::new();
        crate::layout::fit::reserve(
            &mut copied,
            group.len(),
            "Canvas extra range group member copy",
        )?;
        for &member in group {
            crate::operation::check()?;
            copied.push(member);
        }
        extra_groups.push((axis.clone(), *share, copied));
    }
    let mut extra_member_axis_count = 0usize;
    for axis in source.extra_members.keys() {
        if keep_extra_axis(axis) {
            extra_member_axis_count = extra_member_axis_count.checked_add(1).ok_or_else(|| {
                Error::Render("Canvas extra range group index copy count overflow".into())
            })?;
        }
    }
    let mut extra_members = CanvasExtraRangeGroupMemberMap::new();
    reserve_canvas_range_map(
        &mut extra_members,
        extra_member_axis_count,
        "Canvas extra range group index copy",
    )?;
    for (axis, members) in &source.extra_members {
        if !keep_extra_axis(axis) {
            continue;
        }
        crate::operation::check()?;
        let mut copied = CanvasRangeGroupMemberSet::new();
        reserve_canvas_range_group_members(
            &mut copied,
            members.len(),
            "Canvas extra range group member copy",
        )?;
        for &member in members {
            crate::operation::check()?;
            copied.insert(member);
        }
        extra_members.insert(axis.clone(), copied);
    }
    Ok(CanvasRangeGroups {
        x_groups,
        x_shares,
        extra_groups,
        x_members,
        extra_members,
    })
}

fn insert_extra_range_group_members(
    groups: &mut CanvasRangeGroups,
    axis: &AxisRef,
    indices: &[usize],
) -> Result<(), Error> {
    if let Some(members) = groups.extra_members.get_mut(axis) {
        reserve_canvas_range_group_members(
            members,
            indices.len(),
            "Canvas extra range group members",
        )?;
        crate::operation::check()?;
        for &index in indices {
            members.insert(index);
        }
        return Ok(());
    }
    reserve_canvas_range_map(
        &mut groups.extra_members,
        1,
        "Canvas extra range group index",
    )?;
    let mut members = CanvasRangeGroupMemberSet::new();
    reserve_canvas_range_group_members(
        &mut members,
        indices.len(),
        "Canvas extra range group members",
    )?;
    crate::operation::check()?;
    for &index in indices {
        members.insert(index);
    }
    groups.extra_members.insert(axis.clone(), members);
    Ok(())
}

fn copy_occurrence_members(
    members: &[PlotOccurrenceId],
    owner: &str,
) -> Result<Vec<PlotOccurrenceId>, Error> {
    let mut copied = Vec::new();
    crate::layout::fit::reserve(&mut copied, members.len(), owner)?;
    for member in members {
        crate::operation::check()?;
        copied.push(member.clone());
    }
    Ok(copied)
}

fn build_shared_tick_groups(
    specs: Vec<SharedTickGroupSpec>,
    registrations: &[crate::orchestrator::registration::PlotRegistrationBuild<'_>],
    owner: &str,
) -> Result<Vec<Arc<crate::orchestrator::shared_ticks::CanvasSharedTickGroup>>, Error> {
    let mut groups = Vec::new();
    crate::layout::fit::reserve(&mut groups, specs.len(), owner)?;
    for spec in specs {
        crate::operation::check()?;
        groups.push(
            crate::orchestrator::shared_ticks::CanvasSharedTickGroup::new(
                spec.axis,
                spec.members,
                spec.ordinal,
                spec.policy,
                registrations,
            )?,
        );
    }
    Ok(groups)
}

fn fill_canvas_group_index(
    indices: &mut std::collections::HashMap<usize, usize>,
    groups: &[Vec<PlotOccurrenceId>],
    owner: &str,
) -> Result<(), Error> {
    let mut count = 0usize;
    for group in groups {
        crate::operation::check()?;
        count = count
            .checked_add(group.len())
            .ok_or_else(|| Error::Render(format!("{owner} count overflow").into()))?;
    }
    reserve_canvas_range_map(indices, count, owner)?;
    for (group_index, group) in groups.iter().enumerate() {
        for member in group {
            crate::operation::check()?;
            indices.insert(member.slot, group_index);
        }
    }
    Ok(())
}

fn install_shared_range_topology(
    topology: &mut PreparedCanvasTopology,
    reconciled: ReconciledCanvasRanges,
    registrations: &mut [crate::orchestrator::registration::PlotRegistrationBuild<'_>],
) -> Result<(), Error> {
    let ReconciledCanvasRanges {
        y_range_groups,
        x_tick_groups,
        y_tick_groups,
        secondary_tick_groups,
        secondary_ranges,
    } = reconciled;
    topology.y_range_groups = y_range_groups;
    topology.secondary_ranges = secondary_ranges;
    topology.x_tick_groups =
        build_shared_tick_groups(x_tick_groups, &*registrations, "Canvas x tick groups")?;
    topology.y_tick_groups =
        build_shared_tick_groups(y_tick_groups, &*registrations, "Canvas y tick groups")?;
    topology.secondary_tick_groups = build_shared_tick_groups(
        secondary_tick_groups,
        &*registrations,
        "Canvas secondary tick groups",
    )?;
    for group in &topology.x_tick_groups {
        for member in &group.members {
            crate::operation::check()?;
            registrations[member.slot].shared_primary_ticks[0] =
                Some(crate::orchestrator::shared_ticks::SharedCanvasTick {
                    policy: group.policy.clone(),
                    owner: group.owner.clone(),
                });
        }
    }
    for group in &topology.y_tick_groups {
        for member in &group.members {
            crate::operation::check()?;
            registrations[member.slot].shared_primary_ticks[1] =
                Some(crate::orchestrator::shared_ticks::SharedCanvasTick {
                    policy: group.policy.clone(),
                    owner: group.owner.clone(),
                });
        }
    }
    fill_canvas_group_index(
        &mut topology.x_group_index_by_slot,
        &topology.range_groups,
        "Canvas x range group slot index",
    )?;
    fill_canvas_group_index(
        &mut topology.y_group_index_by_slot,
        &topology.y_range_groups,
        "Canvas y range group slot index",
    )?;
    let mut shared_slots = 0usize;
    for group in topology
        .x_tick_groups
        .iter()
        .chain(&topology.y_tick_groups)
        .chain(&topology.secondary_tick_groups)
    {
        shared_slots = shared_slots
            .checked_add(group.members.len())
            .ok_or_else(|| Error::Render("Canvas shared tick group slot index overflow".into()))?;
    }
    reserve_canvas_range_map(
        &mut topology.shared_tick_groups_by_slot,
        shared_slots,
        "Canvas shared tick group slot index",
    )?;
    for group in topology
        .x_tick_groups
        .iter()
        .chain(&topology.y_tick_groups)
        .chain(&topology.secondary_tick_groups)
    {
        for member in &group.members {
            crate::operation::check()?;
            topology
                .shared_tick_groups_by_slot
                .insert((member.slot, group.axis.clone()), Arc::clone(group));
        }
    }
    Ok(())
}

impl Canvas {
    /// Replace a guide role's layout default for Shared and independent Canvas guides.
    #[must_use]
    pub fn guide_text_layout(
        mut self,
        role: crate::guides::GuideTextRole,
        layout: crate::text::TextLayout,
    ) -> Self {
        self.guide_text_layouts[role.index()] = Some(layout);
        self
    }
    /// Construct a gridless canvas that places panels by explicit [`crate::layout::LayoutRect`].
    ///
    /// A free canvas owns no grid cells (`slots()` is empty and grid-only
    /// operations reject explicitly). Panels are added with [`Self::panel_at`]
    /// or [`Self::place_panel_at`] and paint in their current free-panel order
    /// inside their declared rectangles (initially declaration order).
    #[must_use]
    pub fn free() -> Self {
        Self {
            rows: 0,
            guide_text_layouts: [None, None, None],
            columns: 0,
            row_tracks: TrackDeclarations::empty(),
            column_tracks: TrackDeclarations::empty(),
            x_cuts: Vec::new(),
            y_cuts: Vec::new(),
            placements: Arc::new(placement::Placements::free()),
            slot_placements: Arc::new(Vec::new()),
            theme: None,
            default_theme: Theme::captured_default(),
            legend_policy: CanvasLegendPolicy::PerPlot,
            legend_composition: LegendComposition::Combined,
            legend_content: crate::guides::LegendContent::default(),
            root_size: crate::layout::RootRequest::Natural,
            title: crate::Text::UNSET,
            subtitle: crate::Text::UNSET,
            panel_title_alignment: None,
            panel_subtitle_alignment: None,
            caption: crate::Text::UNSET,
            labels: None,
            category_labels: CanvasCategoryLabels::EveryPlot,
            column_headers: Vec::new(),
            row_headers: Vec::new(),
            row_titles: Vec::new(),
            range_groups: Arc::new(CanvasRangeGroups::default()),
            scale_groups: Vec::new(),
            alignments: None,
        }
    }

    /// Construct a non-empty panel grid.
    pub fn grid(rows: usize, columns: usize) -> Result<Self, Error> {
        if rows == 0 || columns == 0 {
            return Err(Error::Data(
                "canvas grid rows and columns must both be greater than zero".into(),
            ));
        }
        let placements = Arc::new(placement::Placements::new(rows, columns)?);
        Ok(Self {
            rows,
            guide_text_layouts: [None, None, None],
            columns,
            row_tracks: TrackDeclarations::empty(),
            column_tracks: TrackDeclarations::empty(),
            x_cuts: Vec::new(),
            y_cuts: Vec::new(),
            placements,
            slot_placements: Arc::new(Vec::new()),
            theme: None,
            default_theme: Theme::captured_default(),
            legend_policy: CanvasLegendPolicy::PerPlot,
            legend_composition: LegendComposition::Combined,
            legend_content: crate::guides::LegendContent::default(),
            root_size: crate::layout::RootRequest::Natural,
            title: crate::Text::UNSET,
            subtitle: crate::Text::UNSET,
            panel_title_alignment: None,
            panel_subtitle_alignment: None,
            caption: crate::Text::UNSET,
            labels: None,
            category_labels: CanvasCategoryLabels::EveryPlot,
            column_headers: Vec::new(),
            row_headers: Vec::new(),
            row_titles: Vec::new(),
            range_groups: Arc::new(CanvasRangeGroups::default()),
            scale_groups: Vec::new(),
            alignments: None,
        })
    }

    /// Construct a zero-based panel grid partitioned by explicit axis cuts.
    ///
    /// Cuts are measured from the parent content box's leading left/top edge in
    /// CSS pixels (`f64` or [`crate::layout::PositionComponent::px`]) or explicit
    /// content-box fractions ([`crate::layout::PositionComponent::fraction`]).
    /// An unsplit axis has one track.
    pub fn split<C>(
        x_cuts: impl IntoIterator<Item = C>,
        y_cuts: impl IntoIterator<Item = C>,
    ) -> Result<Self, Error>
    where
        C: TryInto<crate::layout::PositionComponent>,
        C::Error: Into<Error>,
    {
        fn collect_cuts<C>(
            axis: &str,
            iter: impl IntoIterator<Item = C>,
        ) -> Result<Vec<crate::layout::PositionComponent>, Error>
        where
            C: TryInto<crate::layout::PositionComponent>,
            C::Error: Into<Error>,
        {
            let cuts = crate::data::source::collect_source(iter.into_iter().enumerate().map(
                |(index, item)| {
                    item.try_into().map_err(Into::into).map_err(|error| {
                        error.with_prefix(&format!("Canvas::split {axis}[{index}]"))
                    })
                },
            ))?;
            crate::layout::kernel::validate_cuts(axis, &cuts)?;
            Ok(cuts)
        }
        let x_cuts = collect_cuts("x_cuts", x_cuts)?;
        let y_cuts = collect_cuts("y_cuts", y_cuts)?;
        let columns = x_cuts
            .len()
            .checked_add(1)
            .ok_or_else(|| Error::Data("canvas split column count overflowed".into()))?;
        let rows = y_cuts
            .len()
            .checked_add(1)
            .ok_or_else(|| Error::Data("canvas split row count overflowed".into()))?;
        let mut canvas = Self::grid(rows, columns)?;
        canvas.x_cuts = x_cuts;
        canvas.y_cuts = y_cuts;
        Ok(canvas)
    }

    /// Borrow the declared horizontal split cuts in declaration order.
    #[must_use]
    pub fn get_x_cuts(&self) -> &[crate::layout::PositionComponent] {
        &self.x_cuts
    }

    /// Borrow the declared vertical split cuts in declaration order.
    #[must_use]
    pub fn get_y_cuts(&self) -> &[crate::layout::PositionComponent] {
        &self.y_cuts
    }

    /// Declare the sizing policy of one zero-based Canvas column track.
    ///
    /// Explicit declarations replace that track's ordinary content-stretching
    /// behavior. Cut axes from Canvas::split have fixed cut positions and reject
    /// overlapping track declarations.
    pub fn column_track(
        mut self,
        index: usize,
        size: crate::layout::TrackSize,
    ) -> Result<Self, Error> {
        if !self.placements.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid columns for column_track()".into(),
            ));
        }
        if index >= self.columns {
            return Err(Error::Data(
                format!(
                    "Canvas column_track index {index} out of bounds (canvas has {} columns)",
                    self.columns
                )
                .into(),
            ));
        }
        if !self.x_cuts.is_empty() {
            return Err(Error::Data(
                format!(
                    "Canvas column_track {index} cannot override declared x_cuts; split cut positions are fixed"
                )
                .into(),
            ));
        }
        self.column_tracks
            .declare(index, size, "Canvas column track declarations")?;
        Ok(self)
    }

    /// Declare the sizing policy of one zero-based Canvas row track.
    pub fn row_track(
        mut self,
        index: usize,
        size: crate::layout::TrackSize,
    ) -> Result<Self, Error> {
        if !self.placements.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid rows for row_track()".into(),
            ));
        }
        if index >= self.rows {
            return Err(Error::Data(
                format!(
                    "Canvas row_track index {index} out of bounds (canvas has {} rows)",
                    self.rows
                )
                .into(),
            ));
        }
        if !self.y_cuts.is_empty() {
            return Err(Error::Data(
                format!(
                    "Canvas row_track {index} cannot override declared y_cuts; split cut positions are fixed"
                )
                .into(),
            ));
        }
        self.row_tracks
            .declare(index, size, "Canvas row track declarations")?;
        Ok(self)
    }

    pub(crate) const fn has_track_declarations(&self) -> bool {
        !self.row_tracks.is_empty() || !self.column_tracks.is_empty()
    }

    /// Read the declared sizing policy of one zero-based column track.
    #[must_use]
    pub fn get_column_track(&self, index: usize) -> Option<crate::layout::TrackSize> {
        self.column_tracks.get(index)
    }

    /// Read the declared sizing policy of one zero-based row track.
    #[must_use]
    pub fn get_row_track(&self, index: usize) -> Option<crate::layout::TrackSize> {
        self.row_tracks.get(index)
    }

    /// Clear one declared column-track policy, restoring ordinary track behavior.
    pub fn clear_column_track(mut self, index: usize) -> Result<Self, Error> {
        if !self.placements.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid columns for clear_column_track()".into(),
            ));
        }
        if index >= self.columns {
            return Err(Error::Data(
                format!(
                    "Canvas clear_column_track index {index} out of bounds (canvas has {} columns)",
                    self.columns
                )
                .into(),
            ));
        }
        self.column_tracks
            .clear(index, "Canvas column track declarations")?;
        Ok(self)
    }

    /// Clear one declared row-track policy, restoring ordinary track behavior.
    pub fn clear_row_track(mut self, index: usize) -> Result<Self, Error> {
        if !self.placements.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid rows for clear_row_track()".into(),
            ));
        }
        if index >= self.rows {
            return Err(Error::Data(
                format!(
                    "Canvas clear_row_track index {index} out of bounds (canvas has {} rows)",
                    self.rows
                )
                .into(),
            ));
        }
        self.row_tracks
            .clear(index, "Canvas row track declarations")?;
        Ok(self)
    }

    /// Whether this cell is a declared slot's own anchor, regardless of content.
    /// Host callback owners can check this after replacement without collecting slots.
    #[doc(hidden)]
    #[must_use]
    pub fn contains_slot_anchor(&self, row: usize, column: usize) -> bool {
        self.placements
            .anchor(row, column)
            .is_some_and(|anchor| anchor == row * self.columns + column)
    }

    /// Place native content at a zero-based grid anchor.
    ///
    /// Pass a [`crate::Text`] or `&Text` for a single body with no heading or
    /// title gap. Use [`TextPanel::new`] for a title and body. Bare strings
    /// are local image paths. An owned or borrowed [`crate::guides::LegendGroup`],
    /// [`crate::guides::Legend::groups`], [`crate::guides::LegendEntry`] or
    /// [`crate::guides::LegendSymbol`] supplies an independent authored
    /// explanation or bare key, independent of the Plot legend policy.
    /// [`crate::guides::Legend::from_panel`] moves a Plot's own legend here;
    /// [`crate::guides::Legend::shared()`] moves the Canvas's shared legend here.
    ///
    /// An already erased plot cannot be inserted:
    ///
    /// ```compile_fail
    /// use lichtung_plot::{Canvas, NumericValues, Plot};
    /// let erased: Plot = Plot::scatter(
    ///     NumericValues::new("x", [1.0]),
    ///     NumericValues::new("y", [2.0]),
    /// ).erase();
    /// let _ = Canvas::grid(1, 1).unwrap().panel(0, 0, erased);
    /// ```
    pub fn panel(
        self,
        row: usize,
        column: usize,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.panel_span(row, column, 1, 1, item)
    }

    /// Place native content across a checked rectangle, including internal track gaps.
    /// Only the top-left anchor owns preparation, prose, guides and capture.
    /// ```
    /// use lichtung_plot::{Canvas, NumericValues, Plot};
    /// let plot = || Plot::scatter(NumericValues::new("x",[0.0,1.0]),NumericValues::new("y",[1.0,0.0]));
    /// let canvas = Canvas::grid(2,2)?
    ///     .panel(0,0,plot())?.panel(1,0,plot())?
    ///     .panel_span(0,1,2,1,plot())?;
    /// # let _ = canvas;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    pub fn panel_span(
        mut self,
        row: usize,
        column: usize,
        row_span: usize,
        column_span: usize,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.place_panel(row, column, row_span, column_span, item, false)?;
        Ok(self)
    }

    /// Place a child Canvas at a zero-based grid anchor.
    ///
    /// The child's current declarations are captured into the parent; later
    /// edits to the source value do not change this placement.
    pub fn subgrid(
        self,
        row: usize,
        column: usize,
        child: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.panel(row, column, child)
    }

    /// Place a child Canvas across a checked grid rectangle.
    pub fn subgrid_span(
        self,
        row: usize,
        column: usize,
        row_span: usize,
        column_span: usize,
        child: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.panel_span(row, column, row_span, column_span, child)
    }

    /// Place native content in one cell, removing every intersecting placement in full.
    /// Cells outside this new footprint are freed if their old owner intersects it.
    /// Use [`Self::panel`] instead for strict placement or filling an empty reservation.
    ///
    /// ```
    /// use lichtung_plot::{Canvas, NumericValues, Plot};
    /// let plot = || Plot::scatter(NumericValues::new("x", [0., 1.]), NumericValues::new("y", [1., 2.]));
    /// let canvas = Canvas::grid(2, 3)?.panel_span(0, 0, 2, 2, plot())?
    ///     .set_panel(1, 1, plot())?.panel(0, 0, plot())?;
    /// # let _ = canvas;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    pub fn set_panel(
        self,
        row: usize,
        column: usize,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.set_panel_span(row, column, 1, 1, item)
    }

    /// Replace an occupied region with native content, removing whole intersecting
    /// owners, even when their anchors lie outside the region.
    /// Edge-touching owners remain intact. Empty space permits ordinary insertion.
    ///
    /// Footprint validation and fallible placement resources precede any removal.
    /// Grid dimensions, headers and explicit range-group requests are unchanged;
    /// their normal preflight checks apply to the resulting topology.
    pub fn set_panel_span(
        mut self,
        row: usize,
        column: usize,
        row_span: usize,
        column_span: usize,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.place_panel(row, column, row_span, column_span, item, true)?;
        Ok(self)
    }

    /// Place native content without consuming this Canvas on error.
    ///
    /// `overwrite=false` requires an empty footprint or fills a reservation;
    /// `true` removes
    /// complete intersecting owners as documented by [`Self::set_panel_span`].
    /// Validation/resources precede mutation. Existing Canvas clones are unchanged,
    /// and an unshared Canvas edits its placements without copying the owner set.
    /// Consuming placement builders delegate to this same operation.
    pub fn place_panel(
        &mut self,
        row: usize,
        column: usize,
        row_span: usize,
        column_span: usize,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
        overwrite: bool,
    ) -> Result<(), Error> {
        let footprint = placement::Footprint {
            row,
            column,
            row_span,
            column_span,
        };
        let payload = item.try_into().map_err(Into::into)?.0;
        if let placement::Payload::Axis(axis) = &payload {
            // Validate against the receiving policy before retiring any owner.
            axis.category_ticks(self.labels.as_ref())?;
        }
        if overwrite {
            self.reject_grid_overwrite_affecting_alignments(
                footprint.row,
                footprint.column,
                footprint.row_span,
                footprint.column_span,
            )?;
        }
        if overwrite
            && scale::replacement_affects_scale_groups(
                self,
                footprint.row,
                footprint.column,
                footprint.row_span,
                footprint.column_span,
            )?
        {
            let previous = Arc::clone(&self.placements);
            let replaced = {
                let placements = Arc::make_mut(&mut self.placements);
                placements.replace(footprint, payload)
            };
            if let Err(error) = replaced {
                self.placements = previous;
                return Err(error);
            }
            if let Err(error) = scale::validate_staged_scale_groups(self, &self.scale_groups) {
                self.placements = previous;
                return Err(error);
            }
            return Ok(());
        }
        let placements = Arc::make_mut(&mut self.placements);
        if overwrite {
            placements.replace(footprint, payload)
        } else {
            placements.insert(footprint, payload)
        }
    }

    /// Name an existing anchor without changing its content or footprint.
    pub fn name_panel(mut self, row: usize, column: usize, name: &str) -> Result<Self, Error> {
        Arc::make_mut(&mut self.placements).name(row, column, name)?;
        Ok(self)
    }

    /// Place native content at an explicit [`crate::layout::LayoutRect`].
    ///
    /// `target` accepts a [`crate::layout::LayoutRect`] directly or a
    /// `(name, rect)` pair. Works on [`Self::free`], [`Self::grid`], and
    /// [`Self::split`]; free panels paint in current free-panel order on top of
    /// any grid content and clip to their assigned box.
    pub fn panel_at(
        mut self,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
        target: impl TryInto<crate::layout::FreePanelTarget, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        let _ = self.place_panel_at(item, target)?;
        Ok(self)
    }

    /// Place native content at an explicit [`crate::layout::LayoutRect`] without
    /// consuming this Canvas on failure, returning its stable canonical [`PanelPath`].
    pub fn place_panel_at(
        &mut self,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
        target: impl TryInto<crate::layout::FreePanelTarget, Error: Into<Error>>,
    ) -> Result<PanelPath, Error> {
        let target = target.try_into().map_err(Into::into)?;
        let (name, rect) = target.into_parts();
        if let Some(name) = name.as_deref() {
            self.placements.validate_new_free_name(name)?;
        }
        let payload = item.try_into().map_err(Into::into)?.0;
        if let placement::Payload::Axis(axis) = &payload {
            axis.category_ticks(self.labels.as_ref())?;
        }
        Arc::make_mut(&mut self.placements).insert_free(name, rect, payload)
    }

    /// Read the declared [`crate::layout::LayoutRect`] of a free panel by canonical
    /// [`PanelPath`] or unique panel name, if present.
    #[must_use]
    pub fn get_rect(&self, path: impl Into<PanelPath>) -> Option<crate::layout::LayoutRect> {
        let path = path.into();
        self.placements.get_free_rect(&path)
    }

    /// Resolve a free-panel selector to its canonical owner path without enumerating
    /// all free panels. Host callback owners may use this for a named panel path.
    #[doc(hidden)]
    #[must_use]
    pub fn free_panel_path(&self, path: impl Into<PanelPath>) -> Option<PanelPath> {
        let path = path.into();
        let order = self.placements.resolve_free_order(&path).ok()?;
        Some(
            self.placements
                .owner_path(self.placements.grid_len() + order),
        )
    }

    /// Replace the declared [`crate::layout::LayoutRect`] of an existing free panel
    /// without changing its content, identity, or current paint order.
    pub fn set_rect(
        mut self,
        path: impl Into<PanelPath>,
        rect: impl TryInto<crate::layout::LayoutRect, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.set_panel_rect(path, rect)?;
        Ok(self)
    }

    /// Replace the declared [`crate::layout::LayoutRect`] of an existing free panel
    /// without consuming this Canvas on error.
    pub fn set_panel_rect(
        &mut self,
        path: impl Into<PanelPath>,
        rect: impl TryInto<crate::layout::LayoutRect, Error: Into<Error>>,
    ) -> Result<(), Error> {
        let path = path.into();
        let rect = rect.try_into().map_err(Into::into)?;
        let _ = self.placements.resolve_free_order(&path)?;
        Arc::make_mut(&mut self.placements).set_free_rect(&path, rect)
    }

    /// Move one or more same-level free panels in stable paint order.
    ///
    /// Batch targets retain their current relative order. [`crate::layout::PanelOrder::Above`]
    /// places them at the top, [`crate::layout::PanelOrder::Below`] at the bottom, and
    /// `before`/`after` place them around a current-level free-panel anchor. Duplicate
    /// targets, anchors in the batch, self-anchors, missing, non-free, or cross-level
    /// selectors are rejected before commit.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "ergonomic public builder signature accepts PanelOrder by value"
    )]
    pub fn move_free_panels<P: Into<PanelPath>>(
        mut self,
        paths: impl IntoIterator<Item = P>,
        order: crate::layout::PanelOrder,
    ) -> Result<Self, Error> {
        let orders = self
            .placements
            .resolve_free_batch(paths.into_iter().map(Into::into))?;
        let placements = Arc::make_mut(&mut self.placements);
        if let Some(mapping) = placements.move_free(&orders, &order)? {
            self.remap_range_groups(|order| mapping.get(order).copied())?;
        }
        Ok(self)
    }

    /// Remove one or more same-level free panels atomically.
    ///
    /// Canonical `Free(id)` addresses remain unique and are never reused; removing
    /// a panel that still backs an explicit Canvas axis, legend, range group, scale
    /// group, or another panel's live scientific reference is rejected before commit.
    pub fn remove_free_panels<P: Into<PanelPath>>(
        mut self,
        paths: impl IntoIterator<Item = P>,
    ) -> Result<Self, Error> {
        let orders = self
            .placements
            .resolve_free_batch(paths.into_iter().map(Into::into))?;
        if orders.is_empty() {
            return Ok(self);
        }
        self.validate_free_panel_dependents(&orders)?;
        let placements = Arc::make_mut(&mut self.placements);
        let mapping = placements.remove_free(&orders)?;
        self.remap_range_groups(|order| mapping.get(order).copied().flatten())?;
        Ok(self)
    }

    /// Replace one same-level free panel's content while preserving its canonical
    /// path, name, rectangle, order, and untouched siblings.
    ///
    /// The replacement receives a new mount identity, so references to the old
    /// content do not follow the new declaration. Replacing a panel that still
    /// backs an explicit Canvas dependency is rejected before commit.
    pub fn replace_free_panel(
        mut self,
        path: impl Into<PanelPath>,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        let path = path.into();
        let order = self.placements.resolve_free_order(&path)?;
        self.validate_free_panel_dependents(&[order])?;
        let payload = item.try_into().map_err(Into::into)?.0;
        if let placement::Payload::Axis(axis) = &payload {
            axis.category_ticks(self.labels.as_ref())?;
        }
        let placements = Arc::make_mut(&mut self.placements);
        placements.replace_free_order(order, payload)?;
        Ok(self)
    }

    fn remap_range_groups(
        &mut self,
        free_mapping: impl Fn(usize) -> Option<usize>,
    ) -> Result<(), Error> {
        let grid_len = self.placements.grid_len();
        let remap = |member: usize| -> Result<usize, Error> {
            if member < grid_len {
                return Ok(member);
            }
            free_mapping(member - grid_len)
                .and_then(|order| grid_len.checked_add(order))
                .ok_or_else(|| {
                    Error::Data("Canvas range group references a removed free panel".into())
                })
        };
        let groups = self.own_range_groups()?;
        for group in &mut groups.x_groups {
            crate::operation::check()?;
            for member in group {
                crate::operation::check()?;
                *member = remap(*member)?;
            }
        }
        for (_, _, group) in &mut groups.extra_groups {
            crate::operation::check()?;
            for member in group {
                crate::operation::check()?;
                *member = remap(*member)?;
            }
        }
        let old_x_members = std::mem::take(&mut groups.x_members);
        let mut x_members = CanvasRangeGroupMemberSet::new();
        reserve_canvas_range_group_members(
            &mut x_members,
            old_x_members.len(),
            "Canvas x range group index",
        )?;
        for member in old_x_members {
            crate::operation::check()?;
            x_members.insert(remap(member)?);
        }
        groups.x_members = x_members;
        for members in groups.extra_members.values_mut() {
            let old_members = std::mem::take(members);
            let mut remapped = CanvasRangeGroupMemberSet::new();
            reserve_canvas_range_group_members(
                &mut remapped,
                old_members.len(),
                "Canvas extra range group member index",
            )?;
            for member in old_members {
                crate::operation::check()?;
                remapped.insert(remap(member)?);
            }
            *members = remapped;
        }
        Ok(())
    }

    fn free_reference_target(&self, path: &PanelPath, targets: &[usize]) -> Option<usize> {
        let step = path.steps().first()?;
        let index = self.placements.resolve_step(step).ok()?;
        targets.binary_search(&index).ok().map(|_| index)
    }

    fn element_reference_target(
        &self,
        reference: &crate::elements::ElementRef,
        targets: &[usize],
    ) -> Option<usize> {
        if reference.root_id() != &self.placements.root_id {
            return None;
        }
        let index = self.free_reference_target(reference.panel(), targets)?;
        let owner = self.placements.owner_identity(index)?;
        let nested = reference
            .ancestors()
            .as_slice()
            .iter()
            .any(|ancestor| ancestor == owner);
        (reference.placement_id() == owner || nested).then_some(index)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "validates every live Canvas dependency declaration before a free-panel removal or replacement"
    )]
    fn validate_free_panel_dependents(&self, orders: &[usize]) -> Result<(), Error> {
        let grid_len = self.placements.grid_len();
        let mut targets = Vec::new();
        crate::data::source::reserve_source(&mut targets, orders.len())?;
        for &order in orders {
            let index = grid_len
                .checked_add(order)
                .ok_or_else(|| Error::Render("Canvas free panel index overflowed".into()))?;
            if index >= self.placements.len() {
                return Err(Error::Render(
                    "Canvas free panel dependency target is out of bounds".into(),
                ));
            }
            targets.push(index);
        }
        let fail = |index: usize, dependency: String| {
            Error::Data(
                format!(
                    "cannot remove or replace free panel {}: it is required by {dependency}",
                    self.placements.owner_label(index)
                )
                .into(),
            )
        };
        if targets
            .iter()
            .any(|target| self.range_groups.x_members.contains(target))
        {
            for (group_index, group) in self.range_groups.x_groups.iter().enumerate() {
                crate::operation::check()?;
                for &member in group {
                    if targets.binary_search(&member).is_ok() {
                        return Err(fail(member, format!("Canvas x range group {group_index}")));
                    }
                }
            }
        }
        for (axis, _, group) in &self.range_groups.extra_groups {
            crate::operation::check()?;
            for &member in group {
                if targets.binary_search(&member).is_ok() {
                    return Err(fail(member, format!("Canvas {axis:?} range group")));
                }
            }
        }
        for (group_index, group) in self.alignments().iter().enumerate() {
            crate::operation::check()?;
            for panel in group.panels() {
                crate::operation::check()?;
                if let Some(index) = self.free_reference_target(panel, &targets) {
                    return Err(fail(
                        index,
                        format!("Canvas {:?} alignment group {group_index}", group.axis()),
                    ));
                }
            }
        }
        for (group_index, group) in self.scale_groups.iter().enumerate() {
            crate::operation::check()?;
            for member in &group.members {
                if let Some(index) = self.free_reference_target(member.panel(), &targets) {
                    return Err(fail(index, format!("Canvas scale group {group_index}")));
                }
            }
        }
        crate::operation::check()?;
        let mut legend_dependency = None;
        self.legend_content.visit_native_refs(&mut |reference| {
            if legend_dependency.is_none() {
                if let Some(path) = reference.owner_path() {
                    legend_dependency = self.free_reference_target(path, &targets);
                }
            }
        });
        if let Some(index) = legend_dependency {
            return Err(fail(index, "Canvas legend content native reference".into()));
        }
        let mut implicit_unique_source = false;
        for placement in self.slot_placements.iter() {
            crate::operation::check()?;
            if let Ok((owner, _, _)) = placement.slot_borrow() {
                if let Some(index) = self.free_reference_target(owner, &targets) {
                    return Err(fail(index, "floating reserved-slot placement".into()));
                }
            }
            if let Some(path) = placement.projection_from_path() {
                if let Some(index) = self.free_reference_target(path, &targets) {
                    return Err(fail(
                        index,
                        format!("projection_from({path:?}) at floating reserved-slot placement"),
                    ));
                }
            }
            if let Some(reference) = placement.live_element_ref() {
                if let Some(index) = self.element_reference_target(reference, &targets) {
                    return Err(fail(
                        index,
                        "ElementRef at floating reserved-slot placement".into(),
                    ));
                }
            }
            if placement.projection_from_path().is_none()
                && placement.borrows_unique_base_projection()
            {
                implicit_unique_source = true;
            }
        }
        if implicit_unique_source {
            if let Some(path) = self.unique_plot_panel_path()? {
                if let Some(index) = self.free_reference_target(&path, &targets) {
                    return Err(fail(
                        index,
                        format!(
                            "implicit unique-panel projection at floating reserved-slot placement ({path:?})"
                        ),
                    ));
                }
            }
        }
        for index in 0..self.placements.len() {
            crate::operation::check()?;
            if targets.binary_search(&index).is_ok() {
                continue;
            }
            let Some(payload) = self.placements.payload(index) else {
                continue;
            };
            match payload {
                placement::Payload::Plot(plot) => {
                    for (grid_index, grid) in plot.grid_lines_spec().iter().enumerate() {
                        let Some(reference) = grid.get_axis().borrowed_ref() else {
                            continue;
                        };
                        if reference.path.steps().is_empty() {
                            continue;
                        }
                        if let Some(target) = self.free_reference_target(&reference.path, &targets)
                        {
                            return Err(fail(
                                target,
                                format!(
                                    "GridLines[{grid_index}] Axis::from_panel({:?}, {:?}) on Plot at {}",
                                    reference.path,
                                    reference.axis,
                                    self.placements.owner_label(index)
                                ),
                            ));
                        }
                    }
                }
                placement::Payload::Axis(axis) => {
                    if let Some(reference) = axis.borrowed_ref() {
                        if let Some(target) = self.free_reference_target(&reference.path, &targets)
                        {
                            return Err(fail(
                                target,
                                format!(
                                    "Axis::from_panel({:?}, {:?}) at {}",
                                    reference.path,
                                    reference.axis,
                                    self.placements.owner_label(index)
                                ),
                            ));
                        }
                    }
                }
                placement::Payload::Legend(legend) => {
                    if let crate::guides::LegendSource::Panel(path) = legend.source() {
                        if let Some(target) = self.free_reference_target(path, &targets) {
                            return Err(fail(
                                target,
                                format!(
                                    "Legend::from_panel({path:?}) at {}",
                                    self.placements.owner_label(index)
                                ),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Read declared free panels in current paint and stacking order.
    #[must_use]
    pub fn free_panels(&self) -> Vec<crate::layout::FreePanel> {
        self.placements.free_panels().collect()
    }

    /// Read the declared anchors in row-major order, including reservations.
    /// Covered cells and ordinary undeclared holes are not separate slots.
    pub fn slots(&self) -> Vec<PanelSlot> {
        self.placements.slots().collect()
    }

    /// Declare a real empty slot with a hard minimum CSS size.
    pub fn reserve(
        mut self,
        row: usize,
        column: usize,
        slot: impl TryInto<ReservedSlot, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        let slot = slot.try_into().map_err(Into::into)?;
        Arc::make_mut(&mut self.placements).reserve(row, column, slot)?;
        Ok(self)
    }

    /// Add a floating placement borrowing an actual reserved slot. It retains
    /// the reservation's full footprint and leaves grid occupancy unchanged.
    pub fn panel_placement(
        mut self,
        placement: crate::composition::Placement,
    ) -> Result<Self, Error> {
        self.place_panel_placement(placement)?;
        Ok(self)
    }

    /// Borrowed, failure-safe registration of a floating reserved-slot item.
    pub fn place_panel_placement(
        &mut self,
        placement: crate::composition::Placement,
    ) -> Result<(), Error> {
        if placement.has_owner_dependent_legend() {
            return Err(Error::Data(
                "editable Canvas panel_placement cannot copy Legend::from_panel(...) or Legend::shared(); use Canvas panel routing to move the actual legend or compose on a frozen Output"
                    .into(),
            ));
        }
        let (owner, row, column) = placement.slot_borrow()?;
        self.resolve_reserved_slot(owner, row, column)?;
        let items = Arc::make_mut(&mut self.slot_placements);
        crate::data::source::reserve_source(items, 1)?;
        items.push(placement);
        Ok(())
    }

    fn resolve_canvas_owner_with_theme(
        &self,
        owner: &PanelPath,
    ) -> Result<(&Self, Option<&Theme>), Error> {
        let mut current = self;
        let mut theme = current.get_theme().or(current.get_default_theme());
        for step in owner.steps() {
            let index = current.placements.resolve_step(step)?;
            current = current.placements.canvas(index).ok_or_else(|| {
                Error::Data(
                    format!(
                        "Canvas panel {} is not a nested Canvas grid",
                        current.placements.owner_label(index)
                    )
                    .into(),
                )
            })?;
            if let Some(explicit) = current.get_theme() {
                theme = Some(explicit);
            }
        }
        Ok((current, theme))
    }

    pub(crate) fn resolve_reserved_slot(
        &self,
        owner: &PanelPath,
        row: usize,
        column: usize,
    ) -> Result<(&Self, Option<&Theme>), Error> {
        let (target, effective_theme) = self.resolve_canvas_owner_with_theme(owner)?;
        if !target.placements.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid cells for reserved-slot placement".into(),
            ));
        }
        if row >= target.rows || column >= target.columns {
            return Err(Error::Data(
                format!("Canvas cell ({row}, {column}) is not an actual reserved anchor").into(),
            ));
        }
        if let Some(anchor) = target.placements.anchor(row, column) {
            let expected = row * target.columns + column;
            if anchor != expected {
                let footprint = target
                    .placements
                    .footprint(anchor)
                    .expect("occupied anchor");
                return Err(Error::Data(
                    format!(
                        "Canvas cell ({row}, {column}) is covered by anchor ({}, {})",
                        footprint.row, footprint.column
                    )
                    .into(),
                ));
            }
            if target.placements.reservation(anchor).is_some() {
                return Ok((target, effective_theme));
            }
            if target.placements.vacant(anchor) {
                return Err(Error::Data(
                    format!(
                        "Canvas cell ({row}, {column}) is a vacant template slot, not an actual reserved anchor"
                    )
                    .into(),
                ));
            }
        }
        Err(Error::Data(
            format!("Canvas cell ({row}, {column}) is not an actual reserved anchor").into(),
        ))
    }

    pub(crate) fn resolve_slot_placement_theme(
        &self,
        placement: &crate::composition::Placement,
    ) -> Result<Option<&Theme>, Error> {
        let (owner, row, column) = placement.slot_borrow()?;
        self.resolve_reserved_slot(owner, row, column)
            .map(|(_, theme)| theme)
    }

    pub(crate) fn slot_placements(&self) -> &[crate::composition::Placement] {
        &self.slot_placements
    }

    /// Fill the entire footprint of a named empty slot.
    pub fn panel_named(
        mut self,
        name: &str,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.place_panel_named(name, item, false)?;
        Ok(self)
    }

    /// Explicitly replace the content of a named slot, preserving its footprint.
    pub fn set_panel_named(
        mut self,
        name: &str,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
    ) -> Result<Self, Error> {
        self.place_panel_named(name, item, true)?;
        Ok(self)
    }

    /// Perform named placement without consuming the Canvas on failure.
    /// Returns the actual numeric anchor for host-owned callback retention.
    #[doc(hidden)]
    pub fn place_panel_named(
        &mut self,
        name: &str,
        item: impl TryInto<PanelContent, Error: Into<Error>>,
        overwrite: bool,
    ) -> Result<(usize, usize), Error> {
        let index = self.placements.named_grid_index(name)?;
        let footprint = self.placements.footprint(index).expect("named anchor");
        self.place_panel(
            footprint.row,
            footprint.column,
            footprint.row_span,
            footprint.column_span,
            item,
            overwrite,
        )?;
        Ok((footprint.row, footprint.column))
    }

    pub(crate) fn free_owner_rect_bits(&self, decl_id: usize) -> Option<[u64; 5]> {
        self.placements.free_rect_bits_by_id(decl_id)
    }

    pub(crate) fn named_free_panels(&self) -> Result<Vec<(Arc<str>, usize)>, Error> {
        self.placements.named_free_panels()
    }

    pub(crate) fn owner_topology(&self, index: usize) -> Option<[usize; 6]> {
        let owner = self.placements.footprint(index)?;
        Some([
            self.rows,
            self.columns,
            owner.row,
            owner.column,
            owner.row_span,
            owner.column_span,
        ])
    }

    pub(crate) fn owner_topology_at(&self, (row, column): (usize, usize)) -> Option<[usize; 6]> {
        self.owner_topology(row * self.columns + column)
    }

    pub(crate) fn range_group_contains(&self, index: usize) -> bool {
        self.range_groups.x_members.contains(&index)
    }

    fn range_group_member_exists(&self, axis: &AxisRef, index: usize) -> bool {
        if *axis == AxisRef::X {
            return self.range_group_contains(index);
        }
        self.range_groups
            .extra_members
            .get(axis)
            .is_some_and(|members| members.contains(&index))
    }

    fn own_range_groups(&mut self) -> Result<&mut CanvasRangeGroups, Error> {
        if Arc::strong_count(&self.range_groups) != 1 {
            let copied = copy_canvas_range_groups(&self.range_groups, None)?;
            self.range_groups = crate::data::source::source_arc(copied)?;
        }
        Ok(Arc::get_mut(&mut self.range_groups).expect("unique Canvas range groups"))
    }

    fn commit_x_range_group(
        &mut self,
        share: crate::scales::RangeShare,
        indices: Vec<usize>,
    ) -> Result<(), Error> {
        let groups = self.own_range_groups()?;
        crate::layout::fit::reserve_growth(&mut groups.x_groups, 1, "Canvas x range groups")?;
        crate::layout::fit::reserve_growth(&mut groups.x_shares, 1, "Canvas x range shares")?;
        reserve_canvas_range_group_members(
            &mut groups.x_members,
            indices.len(),
            "Canvas x range group index",
        )?;
        crate::operation::check()?;
        for &index in &indices {
            groups.x_members.insert(index);
        }
        groups.x_groups.push(indices);
        groups.x_shares.push(share);
        Ok(())
    }

    fn commit_extra_range_group(
        &mut self,
        axis: AxisRef,
        share: crate::scales::RangeShare,
        indices: Vec<usize>,
    ) -> Result<(), Error> {
        let groups = self.own_range_groups()?;
        crate::layout::fit::reserve_growth(
            &mut groups.extra_groups,
            1,
            "Canvas extra range groups",
        )?;
        insert_extra_range_group_members(groups, &axis, &indices)?;
        groups.extra_groups.push((axis, share, indices));
        Ok(())
    }

    /// Fallible, in-place range-group declaration used by language bindings.
    #[doc(hidden)]
    pub fn declare_range_group<P: Into<PanelPath>>(
        &mut self,
        axis: AxisRef,
        share: crate::scales::RangeShare,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<(), Error> {
        if matches!(axis, AxisRef::Floating(_)) {
            return Err(Error::Data(
                "Canvas range groups support primary x/y and secondary axes".into(),
            ));
        }
        let mut indices = Vec::new();
        let mut seen: Option<CanvasRangeGroupMemberSet> = None;
        for panel in panels {
            crate::operation::check()?;
            let panel = panel.into();
            let index = match panel.steps() {
                [PanelStep::Cell(row, column)]
                    if *row < self.rows
                        && *column < self.columns
                        && self.placements.anchor(*row, *column).is_none() =>
                {
                    row * self.columns + column
                }
                [step] => self.placements.resolve_step(step)?,
                _ => {
                    return Err(Error::Data(
                        format!(
                            "Canvas range group requires a direct panel address, got {panel:?}"
                        )
                        .into(),
                    ));
                }
            };
            crate::operation::check()?;
            let duplicate = match &seen {
                Some(set) => set.contains(&index),
                None => indices.contains(&index),
            } || self.range_group_member_exists(&axis, index);
            if duplicate {
                return Err(Error::Data(
                    format!(
                        "Canvas range group repeats panel {}",
                        self.placements.owner_label(index)
                    )
                    .into(),
                ));
            }
            if let Some(set) = &mut seen {
                reserve_canvas_range_group_members(set, 1, "Canvas range group batch index")?;
                set.insert(index);
            } else if indices.len() == 1 {
                let mut set = CanvasRangeGroupMemberSet::new();
                reserve_canvas_range_group_members(&mut set, 2, "Canvas range group batch index")?;
                set.insert(indices[0]);
                set.insert(index);
                seen = Some(set);
            }
            crate::layout::fit::reserve_growth(&mut indices, 1, "Canvas range group members")?;
            indices.push(index);
        }
        if indices.is_empty() {
            return Err(Error::Data(
                "canvas range group must contain at least one panel".into(),
            ));
        }
        if axis == AxisRef::X {
            self.commit_x_range_group(share, indices)
        } else {
            self.commit_extra_range_group(axis, share, indices)
        }
    }

    fn category_bands(&self) -> Result<Vec<Vec<usize>>, Error> {
        let mut bands = Vec::new();
        let mut row = 0;
        while row < self.rows {
            let mut complete = true;
            let first = self
                .placements
                .anchor(row, 0)
                .filter(|&index| {
                    self.placements.plot(index).is_some() || self.placements.vacant(index)
                })
                .ok_or_else(|| {
                    Error::Data("shared category band requires a first-column Plot owner".into())
                })?;
            let band = self.placements.footprint(first).expect("occupied anchor");
            if band.row != row {
                return Err(Error::Data(
                    "shared category row intervals do not agree".into(),
                ));
            }
            let mut members = Vec::new();
            let mut column = 0;
            while column < self.columns {
                let index = self
                    .placements
                    .anchor(row, column)
                    .filter(|&index| {
                        self.placements.plot(index).is_some() || self.placements.vacant(index)
                    })
                    .ok_or_else(|| {
                        Error::Data(
                            "shared category band requires Plot peers across every column".into(),
                        )
                    })?;
                let footprint = self.placements.footprint(index).expect("occupied anchor");
                if footprint.row != band.row || footprint.row_span != band.row_span {
                    return Err(Error::Data(
                        "shared category owners must cover the same row interval".into(),
                    ));
                }
                crate::data::source::reserve_source(&mut members, 1)?;
                members.push(index);
                complete &= !self.placements.vacant(index);
                column += footprint.column_span;
            }
            if complete {
                crate::data::source::reserve_source(&mut bands, 1)?;
                bands.push(members);
            }
            row += band.row_span;
        }
        Ok(bands)
    }

    /// Set per-panel, shared, or hidden behavior for scientific legends.
    #[must_use]
    pub fn legend_policy(mut self, policy: CanvasLegendPolicy) -> Self {
        self.legend_policy = policy;
        self
    }

    /// Replace the semantic composition of a Shared discrete guide.
    ///
    /// Combined is the default. Under Shared this selection owns every
    /// contribution; stored child selections remain unchanged. PerPlot, Hidden
    /// and all-continuous guides leave this value inactive. Theme, placement and
    /// legend-policy call order are independent.
    /// ```
    /// use lichtung_plot::{Canvas, guides::{CanvasLegendPolicy, LegendComposition}};
    /// let canvas = Canvas::grid(1, 2)?
    ///     .legend_composition(LegendComposition::Separate)
    ///     .legend_policy(CanvasLegendPolicy::Shared);
    /// # let _ = canvas;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    #[must_use]
    pub const fn legend_composition(mut self, composition: LegendComposition) -> Self {
        self.legend_composition = composition;
        self
    }

    /// Replace the declarative content plan for this Canvas's
    /// [`Shared`](CanvasLegendPolicy::Shared) legend.
    ///
    /// Pass [`LegendContent::default()`](crate::guides::LegendContent::default)
    /// to restore automatic Shared legend generation. Under `PerPlot` or
    /// `Hidden`, the stored plan is preserved without taking effect or
    /// forwarding to child Plots, and becomes active again when switching back
    /// to `Shared`.
    /// ```
    /// use lichtung_plot::{
    ///     Canvas, Color,
    ///     guides::{CanvasLegendPolicy, LegendContent, LegendEntry, LegendGroup, LegendSymbol},
    /// };
    /// let note = LegendGroup::entries([LegendEntry::new(
    ///     "threshold",
    ///     LegendSymbol::line(Color::rgb(20, 40, 80)),
    /// )])?;
    /// let canvas = Canvas::grid(1, 2)?
    ///     .legend_content(LegendContent::append(note)?)
    ///     .legend_policy(CanvasLegendPolicy::Shared);
    /// assert_eq!(canvas.get_legend_content().append_groups().len(), 1);
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    #[must_use]
    pub fn legend_content(mut self, content: crate::guides::LegendContent) -> Self {
        self.legend_content = content;
        self
    }

    /// Borrow this Canvas's declared [`LegendContent`](crate::guides::LegendContent) plan.
    #[must_use]
    pub const fn get_legend_content(&self) -> &crate::guides::LegendContent {
        &self.legend_content
    }

    /// Set the title alignment default for embedded Plots, independently of Canvas prose.
    ///
    /// An explicit Plot title instruction wins; otherwise this wins over that
    /// Plot's theme default. Start and End mean the physical left and right edges
    /// of each Plot's inset content span. Headers and TextPanel text are unaffected.
    /// ```
    /// use lichtung_plot::{Canvas, NumericValues, Plot, Theme, text::TextAlignment};
    /// let canvas = Canvas::grid(1, 1)?
    ///     .panel_title_alignment(TextAlignment::Start)
    ///     .panel_subtitle_alignment(TextAlignment::End)
    ///     .theme(Theme::nature())
    ///     .panel(0, 0, Plot::scatter(
    ///         NumericValues::new("x", [1.0, 2.0]),
    ///         NumericValues::new("y", [2.0, 1.0]),
    ///     ).title("Panel title").subtitle("Panel subtitle"))?;
    /// # let _ = canvas;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    #[must_use]
    pub const fn panel_title_alignment(mut self, alignment: crate::text::TextAlignment) -> Self {
        self.panel_title_alignment = Some(alignment);
        self
    }

    /// Set the subtitle alignment default for embedded Plots only.
    ///
    /// An explicit Plot subtitle instruction wins; otherwise this wins over the
    /// optional Plot-theme subtitle default and final effective title alignment.
    /// Theme and alignment attachment order is independent. Canvas-owned prose
    /// and captions use their own Text instructions over their complete theme roles.
    #[must_use]
    pub const fn panel_subtitle_alignment(mut self, alignment: crate::text::TextAlignment) -> Self {
        self.panel_subtitle_alignment = Some(alignment);
        self
    }

    /// Add one measured header spanning contiguous canvas columns.
    /// Text can replace the complete Canvas header style and align its lines;
    /// the block remains centered over the declared span.
    pub fn column_header(
        mut self,
        start_column: usize,
        span: usize,
        text: impl Into<crate::Text>,
    ) -> Result<Self, Error> {
        if !self.placements.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid columns for column_header()".into(),
            ));
        }
        let header = canvas_header(start_column, span, text.into(), self.columns, "column")?;
        validate_header_overlap(&self.column_headers, &header, "column")?;
        self.column_headers.push(header);
        Ok(self)
    }

    /// Add one measured header spanning contiguous canvas rows.
    /// Local Text style owns its font-relative padding. Line alignment defaults
    /// to Center inside the block positioned beside the declared rows.
    pub fn row_header(
        mut self,
        start_row: usize,
        span: usize,
        text: impl Into<crate::Text>,
    ) -> Result<Self, Error> {
        if !self.placements.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid rows for row_header()".into(),
            ));
        }
        let header = canvas_header(start_row, span, text.into(), self.rows, "row")?;
        validate_header_overlap(&self.row_headers, &header, "row")?;
        self.row_headers.push(header);
        Ok(self)
    }

    /// Add one measured title centered above every panel in one canvas row.
    /// Text retains an independent complete style and line alignment, defaulting
    /// to the Canvas header role and Center.
    pub fn row_title(mut self, row: usize, text: impl Into<crate::Text>) -> Result<Self, Error> {
        if !self.placements.is_grid() {
            return Err(Error::Data(
                "Canvas::free() has no grid rows for row_title()".into(),
            ));
        }
        let title = canvas_header(row, 1, text.into(), self.rows, "row title")?;
        validate_header_overlap(&self.row_titles, &title, "row title")?;
        self.row_titles.push(title);
        Ok(self)
    }

    /// Configure duplicate categorical-label handling across the grid.
    #[must_use]
    pub const fn category_labels(mut self, policy: CanvasCategoryLabels) -> Self {
        self.category_labels = policy;
        self
    }

    /// Couple the automatic continuous or temporal range of declared panels on `axis`
    /// with default [`crate::scales::RangeShare::Domain`].
    pub fn range_group<P: Into<PanelPath>>(
        self,
        axis: AxisRef,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<Self, Error> {
        self.range_group_with(axis, crate::scales::RangeShare::Domain, panels)
    }

    /// Couple axis domains (`Domain`) or both domains and generated ticks (`Ticks`)
    /// across declared panels on `AxisRef::X`, `AxisRef::Y`, or `AxisRef::Secondary`.
    pub fn range_group_with<P: Into<PanelPath>>(
        mut self,
        axis: AxisRef,
        share: crate::scales::RangeShare,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<Self, Error> {
        self.declare_range_group(axis, share, panels)?;
        Ok(self)
    }

    /// Share the full primary aesthetic scale `channel` across the selected panels.
    ///
    /// Paths are relative to this Canvas level; single-step paths address direct panels while
    /// multi-step paths may drill through nested Canvas owners to descendant Plots.
    pub fn scale_group<P: Into<PanelPath>>(
        self,
        channel: crate::scales::ScaleChannel,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<Self, Error> {
        self.scale_group_channel_with(crate::scales::ScaleShare::Full, channel, panels)
    }

    /// Share the primary aesthetic scale `channel` in `share` mode (`Full` or `Domain`) across panels.
    pub fn scale_group_channel_with<P: Into<PanelPath>>(
        self,
        share: crate::scales::ScaleShare,
        channel: crate::scales::ScaleChannel,
        panels: impl IntoIterator<Item = P>,
    ) -> Result<Self, Error> {
        let refs = panels
            .into_iter()
            .map(|p| {
                crate::scales::ScaleRef::at(p.into(), crate::elements::LayerSlot::Primary, channel)
            })
            .collect::<Vec<_>>();
        self.scale_group_with(share, refs)
    }

    // Local and cross-level scale resolution live in `canvas::scale`.

    /// Share complete scales (`Full`) or only numeric training domains (`Domain`) across `members`.
    ///
    /// Member paths are relative to this Canvas level and may address direct or descendant Plots.
    /// Atomic: rejects nonexistent/vacant/non-plot panels, nonexistent layers, inactive/fixed
    /// channels, invalid component indices, duplicate resolved members (including aliases such
    /// as panel name vs `(row, col)` or `Color` vs `PointColor`), incompatible `Full` output
    /// declarations (e.g. `SizeMode::Area` vs `Radius`), conflicting units, or conflicting
    /// explicit domains without mutating `self`.
    pub fn scale_group_with(
        mut self,
        share: crate::scales::ScaleShare,
        members: impl IntoIterator<Item = crate::scales::ScaleRef>,
    ) -> Result<Self, Error> {
        let list: Vec<_> = members.into_iter().collect();
        let mut staged = self.scale_groups.clone();
        staged.push(crate::scales::ScaleGroup {
            share,
            members: list,
        });
        scale::validate_staged_scale_groups(&self, &staged)?;
        self.scale_groups = staged;
        Ok(self)
    }

    /// Query the trained or authored numeric domain for an addressed scale on this `Canvas`,
    /// or `None` if the target panel, layer slot, component, or active numeric scale does not exist.
    #[must_use]
    pub fn get_scale(&self, reference: &crate::scales::ScaleRef) -> Option<(f64, f64)> {
        scale::get_canvas_scale(self, reference)
    }

    /// Remove all declared Canvas scale sharing groups and retrain remaining groups.
    #[must_use]
    pub fn clear_scale_groups(mut self) -> Self {
        self.scale_groups.clear();
        self
    }

    /// Remove one declared Canvas scale sharing group by declaration index and retrain remaining groups.
    pub fn clear_scale_group(mut self, index: usize) -> Result<Self, Error> {
        if index >= self.scale_groups.len() {
            return Err(Error::Data(
                format!(
                    "Canvas scale_group index {index} out of bounds (canvas has {} scale groups)",
                    self.scale_groups.len()
                )
                .into(),
            ));
        }
        let mut staged = self.scale_groups.clone();
        staged.remove(index);
        scale::validate_staged_scale_groups(&self, &staged)?;
        self.scale_groups = staged;
        Ok(self)
    }

    /// Remove all declared Canvas axis range sharing groups without consuming this Canvas.
    pub fn clear_range_groups_in_place(&mut self) {
        if let Some(groups) = Arc::get_mut(&mut self.range_groups) {
            *groups = CanvasRangeGroups::default();
        } else {
            self.range_groups = Arc::new(CanvasRangeGroups::default());
        }
    }

    /// Remove all declared Canvas axis range sharing groups (X, Y, and secondary).
    #[must_use]
    pub fn clear_range_groups(mut self) -> Self {
        self.clear_range_groups_in_place();
        self
    }

    /// Remove declared Canvas axis range sharing groups for `axis` without consuming this Canvas.
    pub fn clear_range_group_in_place(&mut self, axis: &AxisRef) -> Result<(), Error> {
        crate::operation::check()?;
        let has_groups = if *axis == AxisRef::X {
            !self.range_groups.x_groups.is_empty()
        } else {
            self.range_groups.extra_members.contains_key(axis)
        };
        if !has_groups {
            return Ok(());
        }
        if let Some(groups) = Arc::get_mut(&mut self.range_groups) {
            if *axis == AxisRef::X {
                groups.x_groups.clear();
                groups.x_shares.clear();
                groups.x_members = CanvasRangeGroupMemberSet::new();
            } else {
                groups.extra_groups.retain(|(a, _, _)| a != axis);
                groups.extra_members.remove(axis);
            }
            return Ok(());
        }
        let replacement = copy_canvas_range_groups(&self.range_groups, Some(axis))?;
        self.range_groups = crate::data::source::source_arc(replacement)?;
        Ok(())
    }

    /// Remove all declared Canvas axis range sharing groups for `axis`.
    ///
    /// Returns an error without changing this Canvas if a snapshot-shared
    /// declaration store cannot be copied within available capacity.
    pub fn clear_range_group(mut self, axis: &AxisRef) -> Result<Self, Error> {
        self.clear_range_group_in_place(axis)?;
        Ok(self)
    }

    /// Borrow declared Canvas scale sharing groups.
    #[must_use]
    pub fn scale_groups(&self) -> &[crate::scales::ScaleGroup] {
        &self.scale_groups
    }

    /// Allocate exactly this width in CSS pixels and derive height from content.
    ///
    /// This replaces the complete request, clearing any height set by
    /// [`Self::size`]. Without a sizing call, both dimensions derive from content.
    /// Zero is rejected during preflight, without a setter panic.
    #[must_use]
    pub const fn width(mut self, width: u32) -> Self {
        self.root_size = crate::layout::RootRequest::width(width as f64);
        self
    }

    /// Cap the natural complete Canvas width; height remains content-driven.
    ///
    /// This replaces any prior sizing request, retains declared topology and
    /// never fills a cap wider than natural content. Embedded Plot sizing requests
    /// remain ignored. Zero rejects during owning-root preflight.
    #[must_use]
    pub const fn max_width(mut self, maximum: u32) -> Self {
        self.root_size = crate::layout::RootRequest::MaxWidth(maximum);
        self
    }

    /// Allocate exactly this width and height in CSS pixels.
    ///
    /// This replaces the complete sizing request. All content must fit without
    /// changing either dimension; zero dimensions reject during preflight.
    /// Embedded Plots do not contribute standalone sizing requests.
    #[must_use]
    pub const fn size(mut self, width: u32, height: u32) -> Self {
        self.root_size = crate::layout::RootRequest::size(width as f64, height as f64);
        self
    }

    /// Request an exact physical page size, using absolute publication units.
    ///
    /// Layout uses the inward spatial budget of this page. Output retains the
    /// original size and exact CSS viewport, independently of the raster DPI.
    pub fn size_with_unit(
        mut self,
        width: f64,
        height: f64,
        unit: crate::layout::SizeUnit,
    ) -> crate::Result<Self> {
        self.root_size = crate::layout::RootRequest::ExactSize(crate::layout::RootSize::with_unit(
            width, height, unit,
        )?);
        Ok(self)
    }

    /// Borrow the authored `title` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_title(&self) -> Option<&crate::Text> {
        self.title.provided()
    }

    /// Borrow the authored `subtitle` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_subtitle(&self) -> Option<&crate::Text> {
        self.subtitle.provided()
    }

    /// Borrow the authored `caption` declaration, excluding automatic defaults.
    #[must_use]
    pub fn get_caption(&self) -> Option<&crate::Text> {
        self.caption.provided()
    }

    /// Borrow the `column_header` anchored at this zero-based index.
    pub fn get_column_header(&self, start: usize) -> Option<&crate::Text> {
        self.column_headers
            .iter()
            .find(|item| item.start == start)
            .map(|item| &item.text)
    }

    /// Borrow the `row_header` anchored at this zero-based index.
    pub fn get_row_header(&self, start: usize) -> Option<&crate::Text> {
        self.row_headers
            .iter()
            .find(|item| item.start == start)
            .map(|item| &item.text)
    }

    /// Borrow the `row_title` anchored at this zero-based index.
    pub fn get_row_title(&self, start: usize) -> Option<&crate::Text> {
        self.row_titles
            .iter()
            .find(|item| item.start == start)
            .map(|item| &item.text)
    }

    /// Set one canvas-level title.
    ///
    /// A plain string replaces content while retaining earlier local style and
    /// layout. Present Text instructions replace the complete style or layout;
    /// an explicit default layout restores owner defaults.
    #[must_use]
    pub fn title(mut self, title: impl Into<crate::Text>) -> Self {
        self.title
            .replace_from(title.into())
            .expect("public Text always has a source");
        self
    }

    /// Set one canvas-level subtitle.
    /// Content and instruction replacement follow [`Self::title`].
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<crate::Text>) -> Self {
        self.subtitle
            .replace_from(subtitle.into())
            .expect("public Text always has a source");
        self
    }

    /// Set one canvas-level caption.
    /// Content and instruction replacement follow [`Self::title`].
    #[must_use]
    pub fn caption(mut self, caption: impl Into<crate::Text>) -> Self {
        self.caption
            .replace_from(caption.into())
            .expect("public Text always has a source");
        self
    }

    fn prose(&self) -> [Option<&crate::Text>; 3] {
        [&self.title, &self.subtitle, &self.caption].map(crate::Text::provided)
    }

    fn prose_alignments(&self) -> [Option<crate::text::TextAlignment>; 3] {
        [&self.title, &self.subtitle, &self.caption].map(crate::Text::alignment_request)
    }

    /// Apply one reusable automatic-label policy to every configured panel.
    #[must_use]
    pub fn labels(mut self, labels: Labels) -> Self {
        self.labels = Some(labels);
        self
    }

    /// Set the Canvas root theme.
    ///
    /// Plots without an explicit theme inherit this theme. A theme selected with
    /// [`crate::Plot::theme`] completely replaces it for that Plot. If this method is
    /// omitted or cleared, the Canvas root uses its construction default or
    /// [`Theme::publication`].
    #[must_use]
    ///
    /// Shared legend spacing is configured only in the complete theme:
    /// ```compile_fail
    /// let _ = lichtung_plot::Canvas::grid(1, 1).unwrap().shared_legend_gap(8.0);
    /// ```
    pub fn theme(mut self, theme: impl Into<Option<Theme>>) -> Self {
        self.theme = theme.into().map(Arc::new);
        self
    }

    /// Set or clear the local construction default without changing the explicit slot.
    #[must_use]
    pub fn default_theme(mut self, theme: impl Into<Option<Theme>>) -> Self {
        self.default_theme = theme.into().map(Arc::new);
        self
    }

    /// Borrow the explicitly selected root theme, if any.
    pub fn get_theme(&self) -> Option<&Theme> {
        self.theme.as_deref()
    }

    /// Borrow the captured or explicitly set construction default, if any.
    pub fn get_default_theme(&self) -> Option<&Theme> {
        self.default_theme.as_deref()
    }

    #[cfg(test)]
    fn render_preflighted(
        root: &crate::layout::FrozenRoot<crate::orchestrator::TextReplayPlan>,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        let (width, height) = root.size().layout_dimensions()?;
        root.plan()
            .replay(width, height, backend, "prepared canvas scene replay")
    }

    /// Validate the complete composed canvas without opening a backend or creating files.
    ///
    /// This checks canvas and grid layout, every chart's plot-specific data and
    /// representability preflight, channel and interval contracts, shared legend
    /// compatibility, and nested self-managed plot restrictions.
    pub fn preflight(&self) -> Result<(), Error> {
        self.preflight_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Preflight the composed canvas using this call's operation options.
    pub fn preflight_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<(), Error> {
        crate::operation::run(options, || {
            if self.slot_placements.is_empty() {
                self.preflight_plan().map(drop)
            } else {
                self.freeze().map(drop)
            }
        })
    }

    /// Prepare this configuration and read its accepted native layout.
    pub fn layout_report(&self) -> Result<crate::layout::LayoutReport, Error> {
        self.layout_report_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Prepare the layout using this call's operation options.
    pub fn layout_report_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::layout::LayoutReport, Error> {
        crate::operation::run(options, || self.layout_report_inner())
    }

    pub(crate) fn layout_report_inner(&self) -> Result<crate::layout::LayoutReport, Error> {
        if !self.slot_placements.is_empty() {
            return Ok(self.freeze()?.layout_report()?.clone());
        }
        Ok(self
            .preflight_plan()?
            .plan()
            .layout_report
            .clone()
            .expect("native accepted layout"))
    }

    /// Prepare and freeze one complete composed scene without creating a file.
    ///
    /// The returned output owns all resources needed for repeated publication.
    pub fn render(&self) -> Result<Output, Error> {
        self.render_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Freeze the composed canvas using this call's operation options.
    pub fn render_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<Output, Error> {
        crate::operation::run(options, || self.freeze())
    }

    /// Freeze the composed canvas and capture its same-operation scientific values.
    pub fn render_with_results(&self) -> Result<crate::stats::RenderWithResults, Error> {
        self.render_with_results_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Freeze its same-operation results with explicit resource options.
    pub fn render_with_results_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::stats::RenderWithResults, Error> {
        crate::operation::run(options, || {
            crate::orchestrator::render_scene_with_results(RootSource::Canvas(self))
        })
    }

    /// Freeze the composed canvas together with its exact same-frame semantic picking index (`02`).
    pub fn render_for_picking(&self) -> Result<crate::elements::PickFrame, Error> {
        self.render_for_picking_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Freeze with semantic picking using explicit operation options (`02`).
    pub fn render_for_picking_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<crate::elements::PickFrame, Error> {
        crate::operation::run(options, || {
            crate::orchestrator::render_scene_for_picking(RootSource::Canvas(self))
        })
    }

    pub(crate) fn freeze(&self) -> Result<Output, Error> {
        #[cfg(test)]
        CANVAS_SCENE_RENDER_CALLS.with(|calls| calls.set(calls.get() + 1));
        Ok(Output::new(crate::orchestrator::render_scene(
            RootSource::Canvas(self),
        )?))
    }

    /// Render the composed canvas once and publish an outlined SVG.
    /// Each call performs a new render and returns a reusable frozen output.
    /// The output filename is completed with `.svg` after conversion.
    pub fn svg(&self, path: impl AsRef<Path>) -> Result<Output, Error> {
        self.svg_with_operation(path, &crate::operation::OperationOptions::default())
    }

    /// Render and publish SVG using this call's operation options.
    pub fn svg_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> Result<Output, Error> {
        self.save_with_operation(path, crate::output::Format::svg(), options)
    }

    /// Render once, publish SVG with selectable text, and return a reusable output.
    /// The output filename is completed with `.svg` after rendering.
    pub fn svg_preserve_text(&self, path: impl AsRef<Path>) -> Result<Output, Error> {
        self.svg_preserve_text_with_operation(path, &crate::operation::OperationOptions::default())
    }

    /// Render and publish SVG using this call's operation options.
    pub fn svg_preserve_text_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> Result<Output, Error> {
        self.save_with_operation(
            path,
            crate::output::Format::svg().preserve_text(true),
            options,
        )
    }

    /// Render once, publish a balanced 300-DPI PNG, and return a reusable output.
    /// The output filename is completed with `.png` after rasterization.
    pub fn png(&self, path: impl AsRef<Path>) -> Result<Output, Error> {
        self.png_with_operation(path, &crate::operation::OperationOptions::default())
    }

    /// Render and publish PNG using this call's operation options.
    pub fn png_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> Result<Output, Error> {
        self.png_with_options_with_operation(path, crate::output::PngOptions::default(), options)
    }

    /// Render once, publish a balanced source-sized PNG without density metadata.
    /// The output filename is completed with `.png` after rasterization.
    pub fn png_preview(&self, path: impl AsRef<Path>) -> Result<Output, Error> {
        self.png_preview_with_operation(path, &crate::operation::OperationOptions::default())
    }

    /// Render and publish PNG using this call's operation options.
    pub fn png_preview_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> Result<Output, Error> {
        self.png_with_options_with_operation(
            path,
            crate::output::PngOptions {
                sizing: crate::output::PngSizing::Source,
                compression: crate::output::PngCompression::Balanced,
            },
            options,
        )
    }

    /// Render once and publish a PNG using the exact caller-provided options.
    /// The output filename is completed with `.png` after rasterization.
    pub fn png_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PngOptions,
    ) -> Result<Output, Error> {
        self.png_with_options_with_operation(
            path,
            options,
            &crate::operation::OperationOptions::default(),
        )
    }

    /// Render and publish PNG with device options in one cancellable operation.
    pub fn png_with_options_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PngOptions,
        operation: &crate::operation::OperationOptions,
    ) -> Result<Output, Error> {
        self.save_with_operation(path, options, operation)
    }

    fn validate_canvas_text(&self, recipe: bool) -> Result<(), Error> {
        for (text, role) in self.prose().into_iter().zip([
            "canvas prose: canvas title",
            "canvas prose: canvas subtitle",
            "canvas prose: canvas caption",
        ]) {
            if let Some(text) = text {
                if recipe {
                    text.validate_recipe_text(role)?;
                } else {
                    text.validate_content(role)?;
                }
            }
        }
        // Headers and panels validate on insertion. Capture also bounds
        // nesting before encoding their run trees.
        if !recipe {
            return Ok(());
        }
        for (headers, role) in [
            (&self.column_headers, "canvas column header"),
            (&self.row_headers, "canvas row header"),
            (&self.row_titles, "canvas row title"),
        ] {
            for header in headers {
                header.text.validate_recipe_text(role)?;
            }
        }
        for panel in self.placements.texts().flatten() {
            panel.validate_recipe_text()?;
        }
        Ok(())
    }

    // Capture can stop before child configuration is reached.
    // Check just the remaining declarations, preserving typed errors as-is.
    fn prefer_text_diagnostic<'a>(
        error: Error,
        remaining: impl Iterator<Item = &'a crate::builder::PlotDescription>,
    ) -> Error {
        if matches!(&error, Error::Data(d) if matches!(d.kind(), crate::errors::DiagnosticKind::Message))
        {
            for plot in remaining {
                if let Err(problem) = plot.validate_display_text() {
                    return problem;
                }
            }
        }
        error
    }

    fn validate_recipe_text(&self) -> Result<(), Error> {
        self.validate_canvas_text(true)
            .map_err(|error| Self::prefer_text_diagnostic(error, self.placements.plots().flatten()))
    }

    fn validate_slot_placements(&self) -> Result<(), Error> {
        for placement in self.slot_placements.iter() {
            if placement.has_owner_dependent_legend() {
                return Err(Error::Data(
                    "editable Canvas panel_placement cannot copy Legend::from_panel(...) or Legend::shared(); use Canvas panel routing to move the actual legend or compose on a frozen Output"
                        .into(),
                ));
            }
            let (owner, row, column) = placement.slot_borrow()?;
            self.resolve_reserved_slot(owner, row, column)?;
        }
        Ok(())
    }

    pub(crate) fn validate_embedded(&self) -> Result<(), Error> {
        let mut stack = Vec::new();
        crate::layout::fit::reserve_growth(&mut stack, 1, "nested Canvas validation stack")?;
        stack.push(self);
        while let Some(canvas) = stack.pop() {
            canvas.validate_alignments()?;
            canvas.validate_slot_placements()?;
            for index in 0..canvas.placements.len() {
                match canvas.placements.payload(index) {
                    Some(placement::Payload::Canvas(child)) => {
                        crate::layout::fit::reserve_growth(
                            &mut stack,
                            1,
                            "nested Canvas validation stack",
                        )?;
                        stack.push(child.as_ref());
                    }
                    Some(placement::Payload::Plot(plot)) => {
                        if matches!(plot.kind(), PlotKind::Matrix | PlotKind::Marginal) {
                            return Err(Error::Data(
                                format!(
                                    "nested Canvas does not support {} plots",
                                    plot.kind().name()
                                )
                                .into(),
                            ));
                        }
                        if plot.has_facets() {
                            return Err(Error::Data(
                                "nested Canvas does not support faceted plots".into(),
                            ));
                        }
                    }
                    Some(
                        placement::Payload::Axis(_)
                        | placement::Payload::Text(_)
                        | placement::Payload::Element(_)
                        | placement::Payload::Legend(_)
                        | placement::Payload::Symbol(_)
                        | placement::Payload::Fixed(_)
                        | placement::Payload::Reserved(_)
                        | placement::Payload::Vacant,
                    )
                    | None => {}
                }
            }
        }
        Ok(())
    }

    fn validate_shared_child(&self, plot: &crate::builder::PlotDescription) -> Result<(), Error> {
        if self.legend_policy != CanvasLegendPolicy::Shared {
            return Ok(());
        }
        if matches!(
            plot.legend_policy_spec(),
            crate::guides::LegendPolicy::Visible(position)
                if position != crate::guides::LegendPosition::Auto
        ) {
            return Err(Error::Data(
                "Canvas shared legend cannot honor explicit per-Plot placement".into(),
            ));
        }
        if plot.legend_policy_spec() != crate::guides::LegendPolicy::Hidden {
            let content = plot.legend_content_spec();
            if content.is_replace() {
                return Err(Error::Data(
                    "Canvas shared legend cannot honor per-Plot LegendContent::replace; declare replacement on the Canvas instead"
                        .into(),
                ));
            }
            if content.has_edits() {
                return Err(Error::Data(
                    "Canvas shared legend cannot honor per-Plot LegendContent edits anchored to a local guide; declare Canvas LegendContent::edit on the merged shared baseline, or use prepend/append for explicit legend ends"
                        .into(),
                ));
            }
        }
        Ok(())
    }

    fn validate_structure(&self) -> Result<Vec<Vec<usize>>, Error> {
        self.validate_structure_with_scales(true)
    }

    fn validate_structure_local(&self) -> Result<Vec<Vec<usize>>, Error> {
        self.validate_structure_with_scales(false)
    }

    fn validate_structure_with_scales(&self, check_scales: bool) -> Result<Vec<Vec<usize>>, Error> {
        self.validate_canvas_text(false).map_err(|error| {
            Self::prefer_text_diagnostic(error, self.placements.plots().flatten())
        })?;
        self.validate_alignments()?;
        let bands = if self.category_labels == CanvasCategoryLabels::FirstColumnPerRow {
            if !self.placements.is_grid() {
                return Err(Error::Data(
                    "CanvasCategoryLabels::FirstColumnPerRow requires a grid Canvas".into(),
                ));
            }
            self.category_bands()?
        } else {
            Vec::new()
        };
        if self.placements.slots().next().is_none() && !self.placements.has_free_panels() {
            return Err(Error::Data(
                "canvas requires at least one configured panel or reservation".into(),
            ));
        }
        self.legend_content.validate()?;
        let mut plots = self.placements.plots().flatten();
        while let Some(plot) = plots.next() {
            let kind = plot.kind();
            if let Err(error) = plot.validate_configuration(kind) {
                return Err(Self::prefer_text_diagnostic(error, plots));
            }
            crate::layout::interior::CompositionChildPolicy::Canvas.validate_child(plot)?;
            self.validate_shared_child(plot)?;
        }
        for (group_index, group) in self.range_groups.x_groups.iter().enumerate() {
            let share = self
                .range_groups
                .x_shares
                .get(group_index)
                .copied()
                .unwrap_or(crate::scales::RangeShare::Domain);
            let mut shared_scale = None;
            for &index in group {
                if let Some((row, column)) = self.placements.grid_coord(index) {
                    self.placements.anchor_index(row, column)?;
                }
                if self.placements.vacant(index) {
                    continue;
                }
                let plot = self.placements.plot(index).ok_or_else(|| {
                    Error::Data(
                        format!(
                            "canvas x-range group references unconfigured panel {}",
                            self.placements.owner_label(index)
                        )
                        .into(),
                    )
                })?;
                if share == crate::scales::RangeShare::Ticks {
                    let scale = plot.axis_scale_spec();
                    if shared_scale.get_or_insert_with(|| scale.clone()) != &scale {
                        return Err(Error::Data(
                            format!(
                                "canvas x-range group panel {} has an incompatible x-axis scale with mode='ticks' (identical scales required)",
                                self.placements.owner_label(index)
                            )
                            .into(),
                        ));
                    }
                }
            }
        }
        if check_scales {
            scale::validate_staged_scale_groups(self, &self.scale_groups)?;
        }
        self.validate_track_constraints()?;
        self.validate_row_titles()?;
        self.validate_slot_placements()?;
        Ok(bands)
    }

    fn validate_track_constraints(&self) -> Result<(), Error> {
        if !self.x_cuts.is_empty() && !self.column_tracks.is_empty() {
            return Err(Error::Data(
                "Canvas column track declarations conflict with declared x_cuts; split cut positions are fixed"
                    .into(),
            ));
        }
        if !self.y_cuts.is_empty() && !self.row_tracks.is_empty() {
            return Err(Error::Data(
                "Canvas row track declarations conflict with declared y_cuts; split cut positions are fixed"
                    .into(),
            ));
        }
        Ok(())
    }

    fn validate_row_titles(&self) -> Result<(), Error> {
        for title in &self.row_titles {
            for index in 0..self.placements.grid_len() {
                let Some(footprint) = self.placements.footprint(index) else {
                    continue;
                };
                let end = footprint.row + footprint.row_span;
                if footprint.row < title.start && title.start < end {
                    return Err(Error::Data(
                        "Canvas row title would cut through a panel footprint".into(),
                    ));
                }
                if footprint.row == title.start
                    && self
                        .placements
                        .plot(index)
                        .is_some_and(|plot| plot.prose()[..2].iter().any(Option::is_some))
                {
                    return Err(Error::Data(
                        format!(
                        "canvas row title cannot coexist with a panel title or subtitle in row {}",
                        title.start
                    )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn continuous_shared_contributors<'v>(
        &self,
        registry: &'v crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
        operation: &'v crate::font::canonical::OperationContext,
    ) -> Result<Vec<crate::decorations::legend::descriptor::ContinuousContributor<'v>>, Error> {
        let mut contributors = Vec::new();
        crate::data::source::reserve_source(&mut contributors, self.placements.len())?;
        for (index, plot) in self.placements.plots().enumerate() {
            crate::operation::check()?;
            let Some(plot) = plot else { continue };
            if plot.color_dimension_key().is_none()
                || plot.legend_policy_spec() == crate::guides::LegendPolicy::Hidden
            {
                continue;
            }
            let Some(crate::orchestrator::root::CanvasAnchor::Plot(id)) = &slots[index] else {
                return Err(Error::Render(
                    "shared continuous guide has no prepared interior".into(),
                ));
            };
            let registered = &registry.panels[id.slot];
            let contributor =
                crate::decorations::legend::descriptor::ContinuousContributor::for_plot(
                    registered,
                    registered.scope.axis_numeric_binding(
                        registered.source,
                        &registered.row_source,
                        operation,
                    )?,
                )?
                .ok_or_else(|| {
                    Error::Render("shared continuous guide has no color identity".into())
                })?;
            contributors.push(contributor);
        }
        Ok(contributors)
    }

    fn validate_continuous_shared_guide(
        &self,
        registry: &crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
        operation: &crate::font::canonical::OperationContext,
        level: usize,
    ) -> Result<(), Error> {
        if self.legend_policy != CanvasLegendPolicy::Shared
            || self.placements.plots().flatten().next().is_none()
        {
            return Ok(());
        }
        let contributors = self.continuous_shared_contributors(registry, slots, operation)?;
        let _ = crate::decorations::legend::descriptor::merge_continuous(
            &operation.root_identity(),
            operation,
            contributors,
            crate::decorations::legend::descriptor::SharedTicksMaterialization::Suppressed,
            Some(level),
        )?;
        Ok(())
    }

    fn prepare_continuous_shared_guide(
        &self,
        registry: &crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
        operation: &crate::font::canonical::OperationContext,
        level: usize,
    ) -> Result<Option<crate::decorations::legend::descriptor::ContinuousDescriptor>, Error> {
        if self.legend_policy != CanvasLegendPolicy::Shared {
            return Ok(None);
        }
        if self.placements.plots().flatten().next().is_none() {
            return Ok(None);
        }

        let contributors = self.continuous_shared_contributors(registry, slots, operation)?;
        let ticks_mode = if self.legend_content.is_replace() {
            if self.legend_content.has_native_refs() {
                crate::decorations::legend::descriptor::SharedTicksMaterialization::Deferred
            } else {
                crate::decorations::legend::descriptor::SharedTicksMaterialization::Suppressed
            }
        } else if self.legend_content.has_edits() {
            crate::decorations::legend::descriptor::SharedTicksMaterialization::Deferred
        } else {
            crate::decorations::legend::descriptor::SharedTicksMaterialization::Immediate
        };
        crate::decorations::legend::descriptor::merge_continuous(
            &operation.root_identity(),
            operation,
            contributors,
            ticks_mode,
            Some(level),
        )
    }

    fn install_shared_continuous_domain(
        &self,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
        descriptor: &crate::decorations::legend::descriptor::ContinuousDescriptor,
    ) -> Result<(), Error> {
        for (index, plot) in self.placements.plots().enumerate() {
            let Some(plot) = plot else { continue };
            if plot.color_dimension_key().is_none()
                || plot.legend_policy_spec() == crate::guides::LegendPolicy::Hidden
            {
                continue;
            }
            let Some(crate::orchestrator::root::CanvasAnchor::Plot(id)) = &slots[index] else {
                continue;
            };
            let registered = &mut registry.panels[id.slot];
            match plot.kind() {
                PlotKind::Heatmap => {
                    if let Some(crate::orchestrator::registration::PreparedFamily::Heatmap(marks)) =
                        &mut registered.family
                    {
                        marks.install_shared_domain(descriptor)?;
                    }
                }
                PlotKind::Beeswarm => {
                    if let Some(crate::orchestrator::registration::PreparedFamily::Beeswarm(
                        marks,
                    )) = &mut registered.family
                    {
                        marks.install_shared_domain(descriptor)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Coordinate scientific categorical color identities before fonts,
    /// independently of guide visibility and section contribution.
    fn shared_color_domains(
        &self,
        registry: &crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
    ) -> Result<
        Vec<(
            crate::data::category::RawField,
            crate::data::category::CategoryDomain,
        )>,
        Error,
    > {
        use crate::data::category::{CategoryDomain, CategoryKey};
        if self.legend_policy != CanvasLegendPolicy::Shared {
            return Ok(Vec::new());
        }
        let mut groups: Vec<(_, CategoryDomain)> = Vec::new();
        crate::data::source::reserve_source(&mut groups, self.placements.len())?;
        for (index, plot) in self.placements.plots().enumerate() {
            let Some(plot) = plot else { continue };
            let Some(field) = plot.categorical_color_field() else {
                continue;
            };
            let values = plot
                .color_category_values()
                .ok_or_else(|| Error::Render("Canvas color field has no original values".into()))?;
            let Some(crate::orchestrator::root::CanvasAnchor::Plot(id)) = &slots[index] else {
                return Err(Error::Render(
                    "Canvas color domain is missing prepared semantics".into(),
                ));
            };
            let group_index =
                crate::data::source::source_position(&groups, |(other, _)| *other == field);
            let domain = if let Some(group_index) = group_index {
                &mut groups[group_index].1
            } else {
                groups.push((
                    field.clone(),
                    CategoryDomain {
                        ordered: Vec::new(),
                    },
                ));
                &mut groups.last_mut().expect("new guide field").1
            };
            for level in crate::layout::interior::guide::observed_color_levels(
                plot,
                std::slice::from_ref(&registry.panels[id.slot]),
            )? {
                let key = CategoryKey::from_raw(field.clone(), values.raw_category(&level)?);
                if !domain.ordered.contains(&key) {
                    crate::data::source::reserve_source(&mut domain.ordered, 1)?;
                    domain.ordered.push(key);
                }
            }
        }
        Ok(groups)
    }

    fn prepare_color_domains(
        &self,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
    ) -> Result<(), Error> {
        let color_domains = self.shared_color_domains(registry, slots)?;
        for (index, plot) in self.placements.plots().enumerate() {
            if let (Some(plot), Some(CanvasAnchor::Plot(id))) = (plot, slots[index].as_ref()) {
                let panel = &mut registry.panels[id.slot];
                if let Some(field) = plot.categorical_color_field() {
                    if let Some((_, domain)) =
                        color_domains.iter().find(|(other, _)| *other == field)
                    {
                        let values = plot.color_category_values().ok_or_else(|| {
                            Error::Render("Canvas color field has no original values".into())
                        })?;
                        let projected = domain.project_for(&field, values)?;
                        panel.set_parent_colors(crate::data::source::source_arc(projected)?);
                    }
                }
                let global_hues = panel
                    .categorical
                    .as_ref()
                    .and_then(|binding| binding.parent.as_deref());
                crate::layout::interior::guide::validate_categorical_scale(
                    plot,
                    std::slice::from_ref(panel),
                    &panel.appearance,
                    global_hues,
                )?;
            }
        }
        Ok(())
    }

    /// Prepare every local contribution or explicit absence, then retain the
    /// one Shared union when selected. No body or font work determines presence.
    fn prepare_discrete_guides(
        &self,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
        root_theme: &ResolvedTheme,
        prefix_path: &PanelPath,
        resources: &crate::font::canonical::OperationContext,
        level: usize,
    ) -> Result<Option<Arc<PreparedGuide>>, Error> {
        let mut contributions = Vec::new();
        crate::data::source::reserve_source(&mut contributions, self.placements.len())?;
        for (index, plot) in self.placements.plots().enumerate() {
            let Some(source) = plot else {
                continue;
            };
            let Some(crate::orchestrator::root::CanvasAnchor::Plot(id)) = &slots[index] else {
                return Err(Error::Render(
                    "Canvas point/path guide is missing prepared semantics".into(),
                ));
            };
            let registered = &mut registry.panels[id.slot];
            let root_guide = crate::layout::interior::guide::prepare_discrete_guides(
                source,
                std::slice::from_mut(registered),
                resources,
                false,
                Some((&self.placements, index)),
            )?;
            if self.legend_policy == CanvasLegendPolicy::Shared {
                if let Some(descriptor) = &root_guide {
                    contributions.push(Arc::clone(descriptor));
                }
            }
        }
        if self.legend_policy != CanvasLegendPolicy::Shared {
            return Ok(None);
        }
        let merged = PreparedGuide::merge(&contributions, &[], "shared canvas legend")?;
        let owner_scope = crate::decorations::legend::discrete::LegendOwnerScope::CanvasShared {
            placements: &self.placements,
            slots,
            panels: &registry.panels,
            prefix_path,
        };
        if self.legend_content.is_replace() {
            return PreparedGuide::compose_shared(
                merged,
                &self.legend_content,
                &[],
                &[],
                self.legend_composition,
                owner_scope,
                Some(level),
                root_theme,
                self.labels.as_ref(),
                resources,
            );
        }
        let (plot_prepend, plot_append) =
            self.collect_shared_plot_legend_groups(&registry.panels, slots)?;
        PreparedGuide::compose_shared(
            merged,
            &self.legend_content,
            &plot_prepend,
            &plot_append,
            self.legend_composition,
            owner_scope,
            Some(level),
            root_theme,
            self.labels.as_ref(),
            resources,
        )
    }

    fn collect_shared_plot_legend_groups<'a>(
        &'a self,
        panels: &'a [crate::orchestrator::registration::PlotRegistrationBuild<'_>],
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
    ) -> Result<
        (
            Vec<crate::decorations::legend::discrete::SharedPlotLegendGroups<'a>>,
            Vec<crate::decorations::legend::discrete::SharedPlotLegendGroups<'a>>,
        ),
        Error,
    > {
        let mut plot_prepend = Vec::new();
        let mut plot_append = Vec::new();
        for (index, plot) in self.placements.plots().enumerate() {
            let Some(source) = plot else {
                continue;
            };
            if source.legend_policy_spec() == crate::guides::LegendPolicy::Hidden {
                continue;
            }
            let content = source.legend_content_spec();
            if content.is_auto() {
                continue;
            }
            let Some(crate::orchestrator::root::CanvasAnchor::Plot(id)) = &slots[index] else {
                return Err(Error::Render(
                    "Canvas shared legend contributor is missing prepared semantics".into(),
                ));
            };
            let registered = &panels[id.slot];
            let prepend = content.prepend_groups();
            if !prepend.is_empty() {
                crate::decorations::legend::discrete::reserve_growth(&mut plot_prepend, 1)?;
                plot_prepend.push(
                    crate::decorations::legend::discrete::SharedPlotLegendGroups {
                        groups: prepend,
                        theme: &registered.appearance,
                        labels: &registered.policy.labels,
                    },
                );
            }
            let append = content.append_groups();
            if !append.is_empty() {
                crate::decorations::legend::discrete::reserve_growth(&mut plot_append, 1)?;
                plot_append.push(
                    crate::decorations::legend::discrete::SharedPlotLegendGroups {
                        groups: append,
                        theme: &registered.appearance,
                        labels: &registered.policy.labels,
                    },
                );
            }
        }
        Ok((plot_prepend, plot_append))
    }

    fn prepare_shared_x(
        &self,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        composition: &PreparedComposition,
    ) -> Result<Vec<Option<(f64, f64)>>, Error> {
        let mut ranges = Vec::new();
        if self.range_groups.x_groups.is_empty() {
            return Ok(ranges);
        }

        stage.reserve_prepared(&mut ranges, self.placements.len(), "shared x domains")?;
        ranges.resize(self.placements.len(), None);
        crate::plots::shared_x::complete_shared_bases(&mut registry.panels, composition)?;
        let PreparedComposition::Canvas(topology) = composition else {
            unreachable!("Canvas shared bases")
        };
        for group in &topology.range_groups {
            for id in group {
                let panel = &registry.panels[id.slot];
                let index = panel.scope.canvas_slot.expect("Canvas slot");
                // Some families complete y later. Only x exists at this point.
                ranges[index] = Some(
                    panel.axes.as_ref().expect("shared x axes").sources()[0]
                        .base_seed
                        .expect("shared x seed")
                        .pair(),
                );
            }
        }
        Ok(ranges)
    }

    fn reconcile_extra_range_groups(
        &self,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<CanvasAnchor>],
    ) -> Result<ReconciledCanvasRanges, Error> {
        let count = self.range_groups.extra_groups.len();
        let mut reconciled = ReconciledCanvasRanges {
            y_range_groups: Vec::new(),
            x_tick_groups: Vec::new(),
            y_tick_groups: Vec::new(),
            secondary_tick_groups: Vec::new(),
            secondary_ranges: std::collections::HashMap::new(),
        };
        crate::layout::fit::reserve(
            &mut reconciled.y_range_groups,
            count,
            "Canvas y range groups",
        )?;
        crate::layout::fit::reserve(&mut reconciled.y_tick_groups, count, "Canvas y tick groups")?;
        crate::layout::fit::reserve(
            &mut reconciled.secondary_tick_groups,
            count,
            "Canvas secondary tick groups",
        )?;
        for (extra_index, (axis, share, group)) in self.range_groups.extra_groups.iter().enumerate()
        {
            crate::operation::check()?;
            if *axis == AxisRef::Y {
                if let Some(resolved) =
                    self.reconcile_y_range_group(registry, slots, *share, group)?
                {
                    let ReconciledYRangeGroup {
                        members,
                        tick_members,
                        tick_policy,
                    } = resolved;
                    if let Some(tick_members) = tick_members {
                        crate::operation::check()?;
                        reconciled.y_tick_groups.push(SharedTickGroupSpec {
                            axis: AxisRef::Y,
                            ordinal: extra_index,
                            members: tick_members,
                            policy: tick_policy.expect("y tick policy"),
                        });
                    }
                    if !members.is_empty() {
                        crate::operation::check()?;
                        reconciled.y_range_groups.push(members);
                    }
                }
            } else if matches!(axis, AxisRef::Secondary { .. }) {
                self.reconcile_secondary_range_group(
                    registry,
                    slots,
                    extra_index,
                    axis,
                    *share,
                    group,
                    &mut reconciled.secondary_ranges,
                    &mut reconciled.secondary_tick_groups,
                )?;
            }
        }
        reconciled.x_tick_groups = self.reconcile_x_tick_groups(registry, slots)?;
        Ok(reconciled)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one Y range-group reconciliation keeps prepared axis validation, temporal bounds and fallible member capture together"
    )]
    fn reconcile_y_range_group(
        &self,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<CanvasAnchor>],
        share: crate::scales::RangeShare,
        group: &[usize],
    ) -> Result<Option<ReconciledYRangeGroup>, Error> {
        let mut member_ids = Vec::new();
        crate::layout::fit::reserve(&mut member_ids, group.len(), "Canvas y range group members")?;
        let mut member_indices = Vec::new();
        crate::layout::fit::reserve(
            &mut member_indices,
            group.len(),
            "Canvas y range group panels",
        )?;
        let mut temporal_kind: Option<crate::coordinates::time::TemporalKind> = None;
        let mut any_temporal = false;
        let mut any_non_temporal = false;
        let mut exact_union: Option<(i128, i128)> = None;
        let mut explicit_window: Option<(f64, f64)> = None;
        let mut auto_union: Option<(f64, f64)> = None;
        let mut group_configured = false;
        let mut any_categorical = false;
        let mut any_continuous = false;
        let mut category_keys: Option<Vec<crate::data::RawKey>> = None;
        let mut category_ticks: Option<Vec<crate::coordinates::AxisTick>> = None;
        for &index in group {
            crate::operation::check()?;
            if let Some((row, column)) = self.placements.grid_coord(index) {
                self.placements.anchor_index(row, column)?;
            }
            if self.placements.vacant(index) {
                continue;
            }
            let Some(plot) = self.placements.plot(index) else {
                return Err(Error::Data(
                    format!(
                        "canvas y-range group panel {} is empty",
                        self.placements.owner_label(index)
                    )
                    .into(),
                ));
            };
            let spec = plot.y_axis_spec();
            let Some(CanvasAnchor::Plot(id)) = &slots[index] else {
                continue;
            };
            crate::operation::check()?;
            let y_src = registry.panels[id.slot]
                .axes
                .as_ref()
                .ok_or_else(|| {
                    Error::Render("Canvas y range group member has no prepared axes".into())
                })?
                .sources()
                .get(1)
                .ok_or_else(|| Error::Render("Canvas y range group member has no y axis".into()))?;
            if let Some(categories) = y_src.categories.as_ref() {
                any_categorical = true;
                if let Some(reference) = &category_keys {
                    if *reference != categories.keys {
                        return Err(Error::Data(
                            "canvas y-range group requires identical original categorical keys and order"
                                .into(),
                        ));
                    }
                } else {
                    category_keys = Some(crate::data::source::collect_source(
                        categories.keys.iter().cloned().map(Ok),
                    )?);
                }
                if share == crate::scales::RangeShare::Ticks {
                    if let Some(reference) = &category_ticks {
                        if *reference != categories.ticks {
                            return Err(Error::Data(
                                "canvas y-range group with mode='ticks' requires matching categorical ticks"
                                    .into(),
                            ));
                        }
                    } else {
                        category_ticks = Some(crate::data::source::collect_source(
                            categories.ticks.iter().cloned().map(Ok),
                        )?);
                    }
                }
            } else {
                any_continuous = true;
            }
            if y_src.temporal.is_some() {
                let scope = &registry.panels[id.slot].scope;
                let effective = plot
                    .effective_primary_axis_spec(
                        1,
                        scope.numeric_owner.original_facet.as_ref(),
                        &scope.panel_path(),
                    )
                    .0;
                if effective.temporal_window.is_some() {
                    group_configured = true;
                }
            }
            if let Some(temporal) = y_src.temporal.as_ref() {
                any_temporal = true;
                match temporal_kind {
                    None => temporal_kind = Some(temporal.kind()),
                    Some(kind) if kind == temporal.kind() => {}
                    Some(_) => {
                        return Err(Error::Data(
                            "canvas y-range group cannot mix incompatible temporal axis kinds"
                                .into(),
                        ));
                    }
                }
                let bounds = temporal.exact_bounds();
                exact_union = Some(
                    exact_union.map_or(bounds, |acc| (acc.0.min(bounds.0), acc.1.max(bounds.1))),
                );
            } else {
                any_non_temporal = true;
                if let Some(win) = spec.window.map(crate::layout::RawWindow::pair) {
                    if let Some(previous) = explicit_window {
                        if (previous.0 - win.0) != 0.0 || (previous.1 - win.1) != 0.0 {
                            return Err(Error::Data(
                                format!(
                                    "canvas y-range group has conflicting explicit windows ({}, {}) and ({}, {})",
                                    previous.0, previous.1, win.0, win.1
                                )
                                .into(),
                            ));
                        }
                    } else {
                        explicit_window = Some(win);
                    }
                }
                if let Some(seed) = y_src.base_seed {
                    let pair = seed.pair();
                    auto_union =
                        Some(auto_union.map_or(pair, |acc| (acc.0.min(pair.0), acc.1.max(pair.1))));
                }
            }
            member_ids.push(id.clone());
            member_indices.push(index);
        }
        if any_categorical && any_continuous {
            return Err(Error::Data(
                "canvas y-range group cannot mix categorical and continuous y axes".into(),
            ));
        }
        if any_categorical {
            let mut tick_members = None;
            let mut tick_policy = None;
            if share == crate::scales::RangeShare::Ticks {
                let mut specs = Vec::new();
                crate::layout::fit::reserve(
                    &mut specs,
                    member_indices.len(),
                    "Canvas y tick specs",
                )?;
                for &index in &member_indices {
                    crate::operation::check()?;
                    specs.push(
                        self.placements
                            .plot(index)
                            .expect("configured y range group panel")
                            .y_axis_spec(),
                    );
                }
                let policy = crate::orchestrator::shared_ticks::SharedTickPolicy::resolve_primary(
                    "canvas y-range group with mode='ticks'",
                    &specs,
                )?;
                for spec in specs.iter().skip(1) {
                    crate::scales::resolve::validate_primary_ticks_compatible(
                        "y", specs[0], spec, None, None,
                    )?;
                }
                tick_members = Some(copy_occurrence_members(
                    &member_ids,
                    "Canvas y tick group members",
                )?);
                tick_policy = Some(policy);
            }
            if tick_members.is_none() {
                return Ok(None);
            }
            return Ok(Some(ReconciledYRangeGroup {
                members: Vec::new(),
                tick_members,
                tick_policy,
            }));
        }
        group_configured |= explicit_window.is_some();
        if any_temporal && any_non_temporal {
            return Err(Error::Data(
                "canvas y-range group cannot mix numeric and temporal y axes".into(),
            ));
        }
        if member_ids.is_empty() {
            return Ok(None);
        }
        let mut shared_numeric: Option<(f64, f64)> = None;
        let mut shared_temporal: Option<(i128, i128)> = None;
        if let Some((ulo, uhi)) = exact_union {
            if ulo >= uhi {
                return Err(Error::Data(
                    "axis domain must be finite and strictly ascending".into(),
                ));
            }
            for id in &member_ids {
                crate::operation::check()?;
                let panel = &mut registry.panels[id.slot];
                let source = panel.source;
                if let Some(axes) = panel.axes.as_mut() {
                    if let Some(y_src) = axes.sources_mut().get_mut(1) {
                        let updated = y_src
                            .temporal
                            .as_ref()
                            .expect("temporal y axis")
                            .with_bounds(ulo, uhi);
                        if let Some(exact) = source.y_axis_spec().temporal_exact_ticks.as_deref() {
                            let _ = updated.validate_exact_ticks(exact, (ulo, uhi), "y-axis")?;
                        }
                        let extent = updated.display_extent()?;
                        y_src.temporal = Some(updated);
                        y_src.base_seed = Some(crate::orchestrator::registration::DisplayExtent {
                            lower: extent.0,
                            upper: extent.1,
                        });
                        y_src.base_provenance = if group_configured {
                            crate::layout::RangeProvenance::Configured
                        } else {
                            crate::layout::RangeProvenance::Shared
                        };
                    }
                }
            }
            shared_temporal = Some((ulo, uhi));
        } else {
            let shared = explicit_window.or(auto_union).ok_or_else(|| {
                Error::Data("canvas y-range group has no resolved numeric domain".into())
            })?;
            if !(shared.0.is_finite() && shared.1.is_finite() && shared.0 < shared.1) {
                return Err(Error::Data(
                    "axis domain must be finite and strictly ascending".into(),
                ));
            }
            for &index in &member_indices {
                crate::operation::check()?;
                let plot = self
                    .placements
                    .plot(index)
                    .expect("configured y range group panel");
                plot.y_axis_spec().scale.validate_range(shared, "y-axis")?;
            }
            for id in &member_ids {
                crate::operation::check()?;
                if let Some(axes) = registry.panels[id.slot].axes.as_mut() {
                    if let Some(y_src) = axes.sources_mut().get_mut(1) {
                        y_src.base_seed = Some(crate::orchestrator::registration::DisplayExtent {
                            lower: shared.0,
                            upper: shared.1,
                        });
                        y_src.base_provenance = if group_configured {
                            crate::layout::RangeProvenance::Configured
                        } else {
                            crate::layout::RangeProvenance::Shared
                        };
                    }
                }
            }
            for &index in &member_indices {
                crate::operation::check()?;
                let plot = self
                    .placements
                    .plot(index)
                    .expect("configured y range group panel");
                if let Some(ticks) = plot.explicit_y_ticks() {
                    let log10 = matches!(
                        plot.y_axis_spec().scale,
                        crate::coordinates::AxisScale::Log10
                    );
                    for tick in ticks {
                        let position = if log10 {
                            crate::numeric::log10(tick.position)?
                        } else {
                            tick.position
                        };
                        if !position.is_finite() || position < shared.0 || position > shared.1 {
                            return Err(Error::Data(
                                format!(
                                    "y-axis explicit tick position {} is outside resolved shared range {}..{}",
                                    tick.position, shared.0, shared.1
                                )
                                .into(),
                            ));
                        }
                    }
                }
            }
            shared_numeric = Some(shared);
        }
        let mut tick_members = None;
        let mut tick_policy = None;
        if share == crate::scales::RangeShare::Ticks {
            let mut specs = Vec::new();
            crate::layout::fit::reserve(&mut specs, member_indices.len(), "Canvas y tick specs")?;
            for &index in &member_indices {
                crate::operation::check()?;
                specs.push(
                    self.placements
                        .plot(index)
                        .expect("configured y range group panel")
                        .y_axis_spec(),
                );
            }
            let policy = crate::orchestrator::shared_ticks::SharedTickPolicy::resolve_primary(
                "canvas y-range group with mode='ticks'",
                &specs,
            )?;
            let mut first: Option<(&crate::layout::AuthoredAxisSpec, Option<String>)> = None;
            for (position, id) in member_ids.iter().enumerate() {
                crate::operation::check()?;
                let zone = if any_temporal {
                    registry.panels[id.slot]
                        .axes
                        .as_ref()
                        .and_then(|axes| axes.sources()[1].temporal.as_ref())
                        .and_then(|temporal| {
                            temporal
                                .effective_zone(policy.time_generation.as_ref())
                                .map(|zone| format!("{zone:?}"))
                        })
                } else {
                    None
                };
                if let Some((first_spec, first_zone)) = &first {
                    crate::scales::resolve::validate_primary_ticks_compatible(
                        "y",
                        first_spec,
                        specs[position],
                        first_zone.as_deref(),
                        zone.as_deref(),
                    )?;
                } else {
                    first = Some((specs[position], zone));
                }
            }
            if let Some(crate::orchestrator::shared_ticks::SharedNumericExact::Rich(ticks)) =
                &policy.numeric_exact
            {
                let shared = shared_numeric.ok_or_else(|| {
                    Error::Render("Canvas y tick policy requires a numeric window".into())
                })?;
                let log10 = registry.panels[member_ids[0].slot]
                    .axes
                    .as_ref()
                    .is_some_and(|axes| {
                        matches!(
                            axes.sources()[1].witness.space,
                            crate::orchestrator::registration::AxisSpace::Continuous(
                                crate::coordinates::AxisScale::Log10
                            )
                        )
                    });
                crate::layout::Axis::validate_exact_ticks(
                    &crate::orchestrator::registration::ExactTicksRef { raw: ticks, log10 },
                    shared,
                    "y-axis",
                )?;
            }
            if let Some(ticks) = &policy.temporal_exact {
                let bounds = shared_temporal.ok_or_else(|| {
                    Error::Render("Canvas y tick policy requires a temporal window".into())
                })?;
                let temporal = registry.panels[member_ids[0].slot]
                    .axes
                    .as_ref()
                    .and_then(|axes| axes.sources()[1].temporal.as_ref())
                    .ok_or_else(|| {
                        Error::Render("Canvas y tick policy requires a temporal axis".into())
                    })?;
                let _ = temporal.validate_exact_ticks(ticks, bounds, "y-axis")?;
            }
            tick_members = Some(copy_occurrence_members(
                &member_ids,
                "Canvas y tick group members",
            )?);
            tick_policy = Some(policy);
        }
        Ok(Some(ReconciledYRangeGroup {
            members: member_ids,
            tick_members,
            tick_policy,
        }))
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "secondary range reconciliation keeps its prepared axes, output maps and group identity explicit"
    )]
    fn reconcile_secondary_range_group(
        &self,
        registry: &crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<CanvasAnchor>],
        extra_index: usize,
        axis: &AxisRef,
        share: crate::scales::RangeShare,
        group: &[usize],
        secondary_ranges_out: &mut crate::orchestrator::root::CanvasSecondaryRangeTable,
        tick_groups_out: &mut Vec<SharedTickGroupSpec>,
    ) -> Result<(), Error> {
        let (sec_side, sec_idx) = match axis {
            AxisRef::Secondary { side, index } => (*side, *index),
            _ => unreachable!("secondary range reconciliation axis"),
        };
        let horiz = sec_side.is_horizontal();
        let mut member_ids = Vec::new();
        crate::layout::fit::reserve(
            &mut member_ids,
            group.len(),
            "Canvas secondary range group members",
        )?;
        let mut member_indices = Vec::new();
        crate::layout::fit::reserve(
            &mut member_indices,
            group.len(),
            "Canvas secondary range group panels",
        )?;
        let mut ref_sec: Option<&crate::coordinates::SecondaryAxis> = None;
        let mut explicit_window: Option<(f64, f64)> = None;
        let mut auto_union: Option<(f64, f64)> = None;
        let mut temporal_extent: Option<(f64, f64)> = None;
        let mut any_temporal = false;
        let mut any_numeric = false;
        for &index in group {
            crate::operation::check()?;
            if let Some((row, column)) = self.placements.grid_coord(index) {
                self.placements.anchor_index(row, column)?;
            }
            if self.placements.vacant(index) {
                continue;
            }
            let Some(plot) = self.placements.plot(index) else {
                return Err(Error::Data(
                    format!(
                        "canvas secondary range group panel {} is empty",
                        self.placements.owner_label(index)
                    )
                    .into(),
                ));
            };
            let Some(sec) = plot.get_secondary_axis_spec(axis) else {
                return Err(Error::Data(
                    format!("canvas secondary range group panel {index} has no axis {axis:?}")
                        .into(),
                ));
            };
            if let Some(first_sec) = ref_sec {
                crate::scales::resolve::validate_secondary_axes_compatible(
                    first_sec,
                    sec,
                    share == crate::scales::RangeShare::Ticks,
                )?;
            } else {
                ref_sec = Some(sec);
            }
            let opts = sec.get_options();
            if matches!(
                sec.kind(),
                crate::coordinates::SecondaryAxisKind::Independent
            ) {
                if let Some(w) = opts.window {
                    if let Some(previous) = explicit_window {
                        if (previous.0 - w.0) != 0.0 || (previous.1 - w.1) != 0.0 {
                            return Err(Error::Data(
                                format!(
                                    "canvas secondary range group for {axis:?} has conflicting explicit windows ({}, {}) and ({}, {})",
                                    previous.0, previous.1, w.0, w.1
                                )
                                .into(),
                            ));
                        }
                    } else {
                        explicit_window = Some(w);
                    }
                }
            }
            let Some(CanvasAnchor::Plot(id)) = &slots[index] else {
                continue;
            };
            crate::operation::check()?;
            member_ids.push(id.clone());
            member_indices.push(index);
            let base_side = usize::from(!horiz);
            let base_pair = registry.panels[id.slot]
                .axes
                .as_ref()
                .and_then(|a| a.sources().get(base_side))
                .and_then(|s| s.base_seed)
                .map(crate::orchestrator::registration::DisplayExtent::pair);
            match sec.kind() {
                crate::coordinates::SecondaryAxisKind::Independent => {
                    if let Some(sec_temp) = registry.panels[id.slot].secondary_temporal.get(axis) {
                        any_temporal = true;
                        let ext = sec_temp.display_extent()?;
                        if let Some(previous) = temporal_extent {
                            if (previous.0 - ext.0) != 0.0 || (previous.1 - ext.1) != 0.0 {
                                return Err(Error::Data(
                                    format!(
                                        "canvas secondary range group for {axis:?} has conflicting temporal windows"
                                    )
                                    .into(),
                                ));
                            }
                        } else {
                            temporal_extent = Some(ext);
                        }
                    } else {
                        any_numeric = true;
                        if opts.window.is_none() {
                            if let Some(b) = registry.panels[id.slot]
                                .secondary_auto_ranges
                                .get(axis)
                                .copied()
                                .or_else(|| {
                                    let slices =
                                        [registry.panels[id.slot].scientific_overlays.as_slice()];
                                    crate::elements::overlay::independent_secondary_auto_bounds(
                                        plot, sec_side, sec_idx, horiz, None, None, &slices,
                                    )
                                })
                                .or(base_pair)
                            {
                                auto_union = Some(
                                    auto_union.map_or(b, |acc| (acc.0.min(b.0), acc.1.max(b.1))),
                                );
                            }
                        }
                    }
                }
                crate::coordinates::SecondaryAxisKind::Converted(tf) => {
                    any_numeric = true;
                    if let Some((b0, b1)) = base_pair {
                        let a = tf.forward(b0)?;
                        let b = tf.forward(b1)?;
                        let pair = if a <= b { (a, b) } else { (b, a) };
                        auto_union = Some(
                            auto_union.map_or(pair, |acc| (acc.0.min(pair.0), acc.1.max(pair.1))),
                        );
                    }
                }
            }
        }
        if any_temporal && any_numeric {
            return Err(Error::Data(
                format!(
                    "canvas secondary range group for {axis:?} cannot mix numeric and temporal axes"
                )
                .into(),
            ));
        }
        if member_ids.is_empty() {
            return Ok(());
        }
        let shared_sec = temporal_extent.or(explicit_window).or(auto_union);
        if let Some(shared_sec) = shared_sec {
            if !(shared_sec.0.is_finite()
                && shared_sec.1.is_finite()
                && shared_sec.0 < shared_sec.1)
            {
                return Err(Error::Data(
                    "axis domain must be finite and strictly ascending".into(),
                ));
            }
            for (position, &index) in member_indices.iter().enumerate() {
                crate::operation::check()?;
                let plot = self
                    .placements
                    .plot(index)
                    .expect("configured secondary range group panel");
                let sec = plot
                    .get_secondary_axis_spec(axis)
                    .expect("configured secondary range group axis");
                let opts = sec.get_options();
                let ctx_name = format!(
                    "secondary axis {:?}[{}]",
                    sec.side(),
                    match axis {
                        AxisRef::Secondary { index, .. } => *index,
                        _ => unreachable!(),
                    }
                );
                if let Some(temporal) = registry.panels[member_ids[position].slot]
                    .secondary_temporal
                    .get(axis)
                {
                    if let Some(exact) = opts.temporal_exact_ticks.as_deref() {
                        let _ = temporal.validate_exact_ticks(
                            exact,
                            temporal.exact_bounds(),
                            &ctx_name,
                        )?;
                    }
                    continue;
                }
                if matches!(
                    sec.kind(),
                    crate::coordinates::SecondaryAxisKind::Independent
                ) {
                    opts.scale.validate_range(shared_sec, "secondary axis")?;
                }
                if let Some(exact) = &opts.exact_ticks {
                    crate::coordinates::secondary::validate_exact_numeric_ticks(
                        exact, shared_sec, &ctx_name,
                    )?;
                    if let crate::coordinates::SecondaryAxisKind::Converted(transform) = sec.kind()
                    {
                        let values: Vec<f64> = exact.iter().map(|tick| tick.position).collect();
                        transform.validate_inverse_points(&values)?;
                    }
                }
                if let Some(ticks) = &opts.inherited_ticks {
                    crate::layout::Axis::validate_ticks(ticks, shared_sec, &ctx_name)?;
                    if let crate::coordinates::SecondaryAxisKind::Converted(transform) = sec.kind()
                    {
                        let values: Vec<f64> = ticks.iter().map(|tick| tick.position).collect();
                        transform.validate_inverse_points(&values)?;
                    }
                }
            }
            for id in &member_ids {
                crate::operation::check()?;
                if !secondary_ranges_out.contains_key(&id.slot) {
                    reserve_canvas_range_map(
                        secondary_ranges_out,
                        1,
                        "Canvas secondary range groups",
                    )?;
                }
                let entries = secondary_ranges_out.entry(id.slot).or_default();
                crate::layout::fit::reserve_growth(entries, 1, "Canvas secondary range entries")?;
                entries.push((axis.clone(), shared_sec));
            }
        }
        if share == crate::scales::RangeShare::Ticks {
            let mut options = Vec::new();
            crate::layout::fit::reserve(
                &mut options,
                member_indices.len(),
                "Canvas secondary tick options",
            )?;
            for &index in &member_indices {
                crate::operation::check()?;
                let plot = self
                    .placements
                    .plot(index)
                    .expect("configured secondary range group panel");
                let sec = plot
                    .get_secondary_axis_spec(axis)
                    .expect("configured secondary range group axis");
                options.push(sec.get_options());
            }
            let context = format!("canvas secondary range group for {axis:?} with mode='ticks'");
            let policy = crate::orchestrator::shared_ticks::SharedTickPolicy::resolve_secondary(
                &context, &options,
            )?;
            let mut first_zone: Option<Option<String>> = None;
            for id in &member_ids {
                crate::operation::check()?;
                if let Some(temporal) = registry.panels[id.slot].secondary_temporal.get(axis) {
                    let zone = temporal
                        .effective_zone(policy.time_generation.as_ref())
                        .map(|zone| format!("{zone:?}"));
                    if let Some(previous) = &first_zone {
                        if previous != &zone {
                            return Err(Error::Data(
                                format!(
                                    "{context}: shared ticks require matching temporal display zones"
                                )
                                .into(),
                            ));
                        }
                    } else {
                        first_zone = Some(zone);
                    }
                }
            }
            if let Some(exact) = &policy.numeric_exact {
                let shared = shared_sec.ok_or_else(|| {
                    Error::Render("Canvas secondary tick policy requires a numeric window".into())
                })?;
                let first_sec = self
                    .placements
                    .plot(member_indices[0])
                    .and_then(|plot| plot.get_secondary_axis_spec(axis))
                    .expect("configured secondary range group axis");
                match exact {
                    crate::orchestrator::shared_ticks::SharedNumericExact::Plain(ticks) => {
                        crate::coordinates::secondary::validate_exact_numeric_ticks(
                            ticks, shared, &context,
                        )?;
                        if let crate::coordinates::SecondaryAxisKind::Converted(transform) =
                            first_sec.kind()
                        {
                            let values: Vec<f64> = ticks.iter().map(|tick| tick.position).collect();
                            transform.validate_inverse_points(&values)?;
                        }
                    }
                    crate::orchestrator::shared_ticks::SharedNumericExact::Rich(ticks) => {
                        crate::layout::Axis::validate_ticks(ticks, shared, &context)?;
                        if let crate::coordinates::SecondaryAxisKind::Converted(transform) =
                            first_sec.kind()
                        {
                            let values: Vec<f64> = ticks.iter().map(|tick| tick.position).collect();
                            transform.validate_inverse_points(&values)?;
                        }
                    }
                }
            }
            if let Some(ticks) = &policy.temporal_exact {
                let temporal = member_ids
                    .iter()
                    .find_map(|id| registry.panels[id.slot].secondary_temporal.get(axis))
                    .ok_or_else(|| {
                        Error::Render(
                            "Canvas secondary tick policy requires a temporal axis".into(),
                        )
                    })?;
                let _ = temporal.validate_exact_ticks(ticks, temporal.exact_bounds(), &context)?;
            }
            let tick_members =
                copy_occurrence_members(&member_ids, "Canvas secondary tick group members")?;
            crate::operation::check()?;
            tick_groups_out.push(SharedTickGroupSpec {
                axis: axis.clone(),
                ordinal: extra_index,
                members: tick_members,
                policy,
            });
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "x tick group reconciliation validates category keys, resolves one merged policy and attaches shared owners"
    )]
    fn reconcile_x_tick_groups(
        &self,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<CanvasAnchor>],
    ) -> Result<Vec<SharedTickGroupSpec>, Error> {
        let count = self
            .range_groups
            .x_groups
            .iter()
            .zip(&self.range_groups.x_shares)
            .filter(|(_, share)| **share == crate::scales::RangeShare::Ticks)
            .count();
        let mut groups = Vec::new();
        crate::layout::fit::reserve(&mut groups, count, "Canvas x tick groups")?;
        for (group_index, (group, &share)) in self
            .range_groups
            .x_groups
            .iter()
            .zip(&self.range_groups.x_shares)
            .enumerate()
        {
            if share != crate::scales::RangeShare::Ticks {
                continue;
            }
            crate::operation::check()?;
            let mut member_ids = Vec::new();
            crate::layout::fit::reserve(
                &mut member_ids,
                group.len(),
                "Canvas x tick group members",
            )?;
            let mut specs = Vec::new();
            crate::layout::fit::reserve(&mut specs, group.len(), "Canvas x tick specs")?;
            for &index in group {
                crate::operation::check()?;
                if self.placements.vacant(index) {
                    continue;
                }
                let Some(plot) = self.placements.plot(index) else {
                    continue;
                };
                let Some(CanvasAnchor::Plot(id)) = slots[index].as_ref() else {
                    continue;
                };
                member_ids.push(id.clone());
                specs.push(plot.x_axis_spec());
            }
            if member_ids.is_empty() {
                continue;
            }
            let category_ticks = registry.panels[member_ids[0].slot]
                .axes
                .as_ref()
                .and_then(|axes| axes.categories(0));
            if let Some(reference) = category_ticks {
                for id in &member_ids[1..] {
                    crate::operation::check()?;
                    let categories = registry.panels[id.slot]
                        .axes
                        .as_ref()
                        .and_then(|axes| axes.categories(0))
                        .ok_or_else(|| {
                            Error::Data(
                                "canvas x-range group cannot mix categorical and continuous x axes"
                                    .into(),
                            )
                        })?;
                    if reference.keys != categories.keys {
                        return Err(Error::Data(
                            "canvas x-range group requires identical original categorical keys and order"
                                .into(),
                        ));
                    }
                    if reference.ticks != categories.ticks {
                        return Err(Error::Data(
                            "canvas x-range group with mode='ticks' requires matching categorical ticks"
                                .into(),
                        ));
                    }
                }
            }
            let policy = crate::orchestrator::shared_ticks::SharedTickPolicy::resolve_primary(
                "canvas x-range group with mode='ticks'",
                &specs,
            )?;
            let mut first: Option<(&crate::layout::AuthoredAxisSpec, Option<String>)> = None;
            for (position, id) in member_ids.iter().enumerate() {
                crate::operation::check()?;
                let zone = registry.panels[id.slot]
                    .axes
                    .as_ref()
                    .and_then(|axes| axes.sources().first())
                    .and_then(|source| source.temporal.as_ref())
                    .and_then(|temporal| {
                        temporal
                            .effective_zone(policy.time_generation.as_ref())
                            .map(|zone| format!("{zone:?}"))
                    });
                if let Some((first_spec, first_zone)) = &first {
                    crate::scales::resolve::validate_primary_ticks_compatible(
                        "x",
                        first_spec,
                        specs[position],
                        first_zone.as_deref(),
                        zone.as_deref(),
                    )?;
                } else {
                    first = Some((specs[position], zone));
                }
            }
            if let Some(crate::orchestrator::shared_ticks::SharedNumericExact::Rich(ticks)) =
                &policy.numeric_exact
            {
                let source = registry.panels[member_ids[0].slot]
                    .axes
                    .as_ref()
                    .and_then(|axes| axes.sources().first())
                    .ok_or_else(|| {
                        Error::Render("Canvas x tick policy requires a prepared x axis".into())
                    })?;
                let range = source
                    .base_seed
                    .ok_or_else(|| {
                        Error::Render("Canvas x tick policy requires a resolved x range".into())
                    })?
                    .pair();
                let log10 = matches!(
                    source.witness.space,
                    crate::orchestrator::registration::AxisSpace::Continuous(
                        crate::coordinates::AxisScale::Log10
                    )
                );
                crate::layout::Axis::validate_exact_ticks(
                    &crate::orchestrator::registration::ExactTicksRef { raw: ticks, log10 },
                    range,
                    "x-axis",
                )?;
            }
            if let Some(ticks) = &policy.temporal_exact {
                let temporal = registry.panels[member_ids[0].slot]
                    .axes
                    .as_ref()
                    .and_then(|axes| axes.sources().first())
                    .and_then(|source| source.temporal.as_ref())
                    .ok_or_else(|| {
                        Error::Render("Canvas x tick policy requires a temporal x axis".into())
                    })?;
                let _ = temporal.validate_exact_ticks(ticks, temporal.exact_bounds(), "x-axis")?;
            }
            groups.push(SharedTickGroupSpec {
                axis: AxisRef::X,
                ordinal: group_index,
                members: member_ids,
                policy,
            });
        }
        Ok(groups)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "root component inputs and their coordinated x domains are prepared together before fonts"
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "nested Canvas preparation receives the shared registry and full ancestor prefix"
    )]
    fn prepare_interiors<'src>(
        &'src self,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'src>,
        appearances: Vec<Option<ResolvedTheme>>,
        prefix_path: &crate::layout::PanelPath,
        prefix_address: &crate::layout::ComponentAddress,
        root_id: &crate::data::InstanceId,
        ancestors: &crate::elements::AncestorChain,
        level: usize,
        scale_plan: &scale::CanvasScalePlan,
    ) -> Result<PreparedCanvasInteriors, Error> {
        let resources = stage.operation();
        let panel_start = registry.panels.len();
        stage.reserve_prepared(
            &mut registry.panels,
            self.placements.len(),
            "Canvas interior inputs",
        )?;
        let mut slots = Vec::new();
        stage.reserve_prepared(&mut slots, self.placements.len(), "Canvas plot occurrences")?;
        let mut borrowed_axes = Vec::new();
        let mut grid_plots = Vec::new();
        let mut inset_parents = Vec::new();
        for (index, (plot, appearance)) in self.placements.plots().zip(appearances).enumerate() {
            let Some(source) = plot else {
                slots.push(match self.placements.payload(index) {
                    Some(placement::Payload::Axis(axis)) => {
                        if axis.is_borrowed() {
                            if borrowed_axes.len() == borrowed_axes.capacity() {
                                let remaining = self.placements.len() - index;
                                let additional = borrowed_axes.capacity().max(4).min(remaining);
                                stage.reserve_prepared(
                                    &mut borrowed_axes,
                                    additional,
                                    "Canvas borrowed axes",
                                )?;
                            }
                            borrowed_axes.push(index);
                            None
                        } else {
                            Some(CanvasAnchor::Axis(
                                crate::orchestrator::root::PreparedAxisAnchor::Standalone(
                                    axis.category_ticks(self.labels.as_ref())?,
                                ),
                            ))
                        }
                    }
                    Some(placement::Payload::Text(_)) => Some(CanvasAnchor::Text),
                    Some(placement::Payload::Legend(_) | placement::Payload::Symbol(_)) => {
                        // Authored guide panels materialize after all levels pass
                        // Shared compatibility validation, before font census.
                        Some(CanvasAnchor::DormantLegend)
                    }
                    Some(placement::Payload::Element(_)) => Some(CanvasAnchor::Element),
                    Some(placement::Payload::Fixed(_)) => Some(CanvasAnchor::Fixed),
                    _ => None,
                });
                continue;
            };
            let plot = plot.expect("configured Canvas source");
            let mut scope = crate::orchestrator::registration::Scope::new(
                plot,
                &resources,
                index,
                self.placements
                    .owner_address_prefixed(prefix_address, index)?,
                crate::orchestrator::registration::RowSelection::Full,
                None,
                None,
            )?;
            let origin = self.placements.owner_origin(index);
            scope.numeric_owner.canvas = origin.grid_cell();
            scope.numeric_owner.free_panel = origin.free_panel();
            scope.numeric_owner.canvas_occurrence = Some(level);
            scope.axis_numeric_owner.canvas = scope.numeric_owner.canvas;
            scope.axis_numeric_owner.free_panel = scope.numeric_owner.free_panel;
            scope.axis_numeric_owner.canvas_occurrence = Some(level);
            if plot.kind() == PlotKind::Matrix {
                slots.push(None);
                continue;
            }
            let local_panel = if let Some((row, column)) = scope.numeric_owner.canvas {
                crate::layout::PanelPath::root().panel(row, column)
            } else {
                let decl_id = scope
                    .numeric_owner
                    .free_panel
                    .expect("configured Canvas panel origin");
                crate::layout::PanelPath::root().free_panel(decl_id)
            };
            let declaring_panel = prefix_path.prefixed(&local_panel);
            let placement = self
                .placements
                .plot_identity(index)
                .expect("configured Canvas plot placement identity")
                .clone();
            let policy =
                crate::orchestrator::registration::PlotScopePolicy::for_source(source, None);
            let id = registry.reserve(
                source,
                scope.address,
                scope.numeric_owner,
                scope.axis_numeric_owner,
                scope.rows,
                scope.render_name,
                policy,
                appearance.expect("configured Canvas panel has a resolved theme"),
                &resources,
            )?;
            let panel = &mut registry.panels[id.slot];
            panel.scope.panel_prefix = prefix_path.clone();
            panel.scope.canvas_slot = Some(index);
            panel.scope.occurrence = crate::elements::OccurrenceIdentity {
                root: root_id.clone(),
                ancestors: ancestors.clone(),
                placement,
                declaring_panel,
            };
            if let Some(labels) = &self.labels {
                panel.policy.labels = labels.for_captured_source(&panel.policy.labels);
            }
            let guide_use = match self.legend_policy {
                CanvasLegendPolicy::Hidden => GuideUse::Hidden,
                CanvasLegendPolicy::Shared
                    if plot.legend_policy_spec() != crate::guides::LegendPolicy::Hidden =>
                {
                    GuideUse::SharedSuppressed
                }
                CanvasLegendPolicy::PerPlot | CanvasLegendPolicy::Shared => {
                    panel.policy.discrete_guide_use
                }
            };
            panel.policy.discrete_guide_use = guide_use;
            panel.policy.continuous_guide_use = guide_use;
            panel.policy.gutter_owner = if self.placements.free_order(index).is_some() {
                crate::orchestrator::registration::GutterOwner::FreePanel
            } else {
                crate::orchestrator::registration::GutterOwner::Composition
            };
            panel.policy.axis_text.tick_labels[1] = self.placements.free_order(index).is_some()
                || self.category_labels != CanvasCategoryLabels::FirstColumnPerRow
                || index.is_multiple_of(self.columns);
            if self.legend_policy == CanvasLegendPolicy::Shared {
                panel.policy.guide_composition = self.legend_composition;
            }
            panel.policy.continuous_materialization = match self.legend_policy {
                CanvasLegendPolicy::Hidden => {
                    crate::orchestrator::registration::ContinuousMaterialization::Suppressed
                }
                CanvasLegendPolicy::Shared if plot.color_dimension_key().is_some() => {
                    crate::orchestrator::registration::ContinuousMaterialization::SharedFinal
                }
                CanvasLegendPolicy::PerPlot | CanvasLegendPolicy::Shared => {
                    crate::orchestrator::registration::ContinuousMaterialization::Local
                }
            };
            if !source.grid_lines_spec().is_empty() {
                if grid_plots.len() == grid_plots.capacity() {
                    let remaining = self.placements.len() - index;
                    let additional = grid_plots.capacity().max(4).min(remaining);
                    stage.reserve_prepared(&mut grid_plots, additional, "Canvas Plot GridLines")?;
                }
                grid_plots.push(index);
            }
            if !source.insets_spec().is_empty() {
                crate::layout::fit::reserve_growth(&mut inset_parents, 1, "Canvas inset parents")?;
                inset_parents.push(id.clone());
            }
            slots.push(Some(crate::orchestrator::root::CanvasAnchor::Plot(id)));
        }
        crate::orchestrator::scientific_overlay::unify_canvas_temporal_axes(
            &mut registry.panels,
            &slots,
            &self.range_groups.x_groups,
            &self.range_groups.x_shares,
            &self.range_groups.extra_groups,
        )?;
        for (index, plot) in self.placements.plots().enumerate() {
            let Some(crate::orchestrator::root::CanvasAnchor::Plot(id)) = &slots[index] else {
                continue;
            };
            let plot = plot.expect("configured Canvas source");
            let panel = &mut registry.panels[id.slot];
            let local_panel = panel.scope.local_panel_path();
            let (reconciled_scales, occurrence) = scale_plan.node_scales(level, index)?;
            panel.scope.scales =
                crate::orchestrator::registration::EffectiveScaleOverrides::from_reconciled(
                    reconciled_scales,
                    occurrence,
                    &local_panel,
                    plot,
                );
            let shared_cat = panel.scope.scales.primary_categorical_scale_arc().cloned();
            let shared_order = panel.scope.scales.primary_categorical_order().cloned();
            if let Some(binding) = panel.categorical.as_mut() {
                binding.install_shared(shared_cat, shared_order);
            }
            crate::orchestrator::scientific_overlay::prepare_panel_scientific_overlays(
                panel, &resources,
            )?;
            let family = match plot.kind() {
                PlotKind::Line | PlotKind::Trajectory | PlotKind::LinePath => {
                    plot.configured_source_rows()?;
                    let (marks, ranges, conditions, hues) = crate::plots::line::PreparedLine::new(
                        plot,
                        panel.data(&resources)?,
                        None,
                        panel
                            .parent_orders
                            .collectives
                            .as_deref()
                            .map(Vec::as_slice),
                    )?;
                    panel
                        .categorical
                        .as_mut()
                        .expect("prepared color binding")
                        .set_local_keys(hues)?;
                    panel.axes = Some(crate::plots::shared_x::prepare_pair_axes(
                        panel,
                        ranges.map(Some),
                        [conditions, None],
                    )?);
                    crate::orchestrator::registration::PreparedFamily::Line {
                        kind: plot.kind(),
                        marks,
                    }
                }
                PlotKind::Scatter => {
                    plot.configured_source_rows()?;
                    let (marks, ranges) =
                        crate::plots::scatter::PreparedScatter::new(plot, panel.data(&resources)?)?;
                    panel.axes = Some(crate::plots::shared_x::prepare_pair_axes(
                        panel,
                        ranges.map(Some),
                        [None, None],
                    )?);
                    crate::orchestrator::registration::PreparedFamily::Scatter(marks)
                }
                _ => {
                    plot.configured_source_rows()?;
                    crate::plots::shared_x::prepare_plot_registration(panel, &resources)?;
                    panel.family.take().expect("prepared reference family")
                }
            };
            panel.family = Some(family);
        }
        crate::orchestrator::scientific_overlay::populate_secondary_auto_ranges(
            &mut registry.panels[panel_start..],
        );
        let producers = crate::data::source::collect_source(
            slots
                .iter()
                .enumerate()
                .filter(|(_, anchor)| anchor.is_some())
                .map(|(index, _)| Ok(GridSlot(index))),
        )?;
        let mut range_groups =
            crate::data::source::collect_source(self.range_groups.x_groups.iter().map(|group| {
                crate::data::source::collect_source(
                    group
                        .iter()
                        .filter(|&&index| !self.placements.vacant(index))
                        .map(|&index| {
                            let Some(CanvasAnchor::Plot(id)) = &slots[index] else {
                                unreachable!("validated Canvas range group")
                            };
                            Ok(id.clone())
                        }),
                )
            }))?;
        range_groups.retain(|group: &Vec<_>| !group.is_empty());
        let composition = PreparedComposition::Canvas(PreparedCanvasTopology {
            slots,
            producers,
            range_groups,
            y_range_groups: Vec::new(),
            alignment_groups: Default::default(),
            x_tick_groups: Vec::new(),
            y_tick_groups: Vec::new(),
            secondary_tick_groups: Vec::new(),
            secondary_ranges: std::collections::HashMap::new(),
            shared_tick_groups_by_slot: std::collections::HashMap::new(),
            x_group_index_by_slot: std::collections::HashMap::new(),
            y_group_index_by_slot: std::collections::HashMap::new(),
            x_group_domains: std::sync::Mutex::default(),
            y_group_domains: std::sync::Mutex::default(),
            tick_spans: std::sync::Mutex::new(std::collections::HashMap::new()),
            secondary_tick_spans: std::sync::Mutex::new(std::collections::HashMap::new()),
            headers: Vec::new(),
            category_bands: Vec::new(),
            shared_guide: None,
            legend_routes: guide_panel::LegendRoutes::default(),
            plot_grid_lines: Vec::new(),
            cross_level_borrows: false,
        });
        let shared_x = self.prepare_shared_x(stage, registry, &composition)?;
        let PreparedComposition::Canvas(mut topology) = composition else {
            unreachable!("Canvas composition")
        };
        let slots = &topology.slots;
        for (index, plot) in self.placements.plots().enumerate() {
            let Some(crate::orchestrator::root::CanvasAnchor::Plot(id)) = &slots[index] else {
                continue;
            };
            let plot = plot.expect("Canvas producer source");
            let panel = &mut registry.panels[id.slot];
            if let Some(
                crate::orchestrator::registration::PreparedFamily::Scatter(_)
                | crate::orchestrator::registration::PreparedFamily::Line { .. },
            ) = &panel.family
            {
                let mut scope = String::new();
                crate::data::source::reserve_source_string(&mut scope, 48)?;
                if level == 0 {
                    write!(scope, "panel-{index}").expect("admitted scope");
                } else {
                    write!(scope, "canvas-{level}-panel-{index}").expect("admitted scope");
                }
                panel
                    .scope
                    .set_render_name(crate::data::source::copy_source_string(&scope)?)?;
                crate::orchestrator::scientific_overlay::sync_overlay_render_name(panel)?;
                let shared_x_window = shared_x.get(index).copied().flatten();
                if plot.kind() == PlotKind::Scatter {
                    crate::plots::shared_x::prepare_scatter_plot(plot, panel, shared_x_window)?;
                } else {
                    crate::plots::shared_x::prepare_line_plot(plot, panel, shared_x_window)?;
                }
            } else {
                let scope_bytes = 22
                    + index
                        .checked_ilog10()
                        .map_or(1, |digits| digits as usize + 1);
                let mut scope = String::new();
                crate::data::source::reserve_source_string(&mut scope, scope_bytes)?;
                if level == 0 {
                    std::fmt::Write::write_fmt(&mut scope, format_args!("panel-{index}"))
                        .map_err(|error| Error::Render(format!("Canvas scope: {error}").into()))?;
                } else {
                    std::fmt::Write::write_fmt(
                        &mut scope,
                        format_args!("canvas-{level}-panel-{index}"),
                    )
                    .map_err(|error| Error::Render(format!("Canvas scope: {error}").into()))?;
                }
                panel.scope.set_render_name(scope)?;
                crate::orchestrator::scientific_overlay::sync_overlay_render_name(panel)?;
                crate::plots::shared_x::prepare_reference_plot(
                    plot,
                    panel,
                    shared_x.get(index).copied().flatten(),
                    self.labels.is_some(),
                    &resources,
                )?;
            }
        }
        for group in &self.range_groups.x_groups {
            crate::operation::check()?;
            if !group.iter().any(|&index| {
                self.placements
                    .plot(index)
                    .is_some_and(|plot| plot.x_axis_spec().window.is_none())
            }) {
                continue;
            }
            for &index in group {
                crate::operation::check()?;
                let Some(crate::orchestrator::root::CanvasAnchor::Plot(id)) = &slots[index] else {
                    continue;
                };
                let registered = &mut registry.panels[id.slot];
                if let Some(crate::orchestrator::registration::PreparedFamily::Waterfall(marks)) =
                    &mut registered.family
                {
                    let numeric = registered.scope.numeric_binding(
                        registered.source,
                        &registered.row_source,
                        &resources,
                    )?;
                    let axes = registered.axes.as_ref().ok_or_else(|| {
                        Error::Render("Waterfall total window scope missing".into())
                    })?;
                    let source = registered.source;
                    marks.prepare_totals(
                        crate::plots::waterfall::WaterfallTotalsPrepare {
                            numeric,
                            axes: [axes.axis(source, 0), axes.axis(source, 1)],
                            format: source.total_format_spec(),
                        },
                        true,
                    )?;
                }
            }
        }
        let reconciled = self.reconcile_extra_range_groups(registry, slots)?;
        install_shared_range_topology(&mut topology, reconciled, &mut registry.panels)?;
        topology.alignment_groups = self.prepared_alignment_groups(&topology.slots)?;
        Ok(PreparedCanvasInteriors {
            topology,
            borrowed_axes,
            grid_plots,
            inset_parents,
        })
    }

    fn preflight_plan(
        &self,
    ) -> Result<crate::layout::FrozenRoot<crate::orchestrator::TextReplayPlan>, Error> {
        crate::orchestrator::plan_scene(RootSource::Canvas(self))
    }

    pub(crate) const fn sizing_request(&self) -> crate::layout::RootRequest {
        self.root_size
    }

    pub(crate) fn set_sizing_request(&mut self, request: crate::layout::RootRequest) {
        self.root_size = request;
    }

    fn prepared_headers(&self) -> Result<Vec<CanvasHeaderSource>, Error> {
        crate::data::source::collect_source(
            [
                (CanvasHeaderRole::Column, self.column_headers.len()),
                (CanvasHeaderRole::Row, self.row_headers.len()),
                (CanvasHeaderRole::RowTitle, self.row_titles.len()),
            ]
            .into_iter()
            .flat_map(|(role, count)| {
                (0..count).map(move |declaration| {
                    Ok(CanvasHeaderSource {
                        role: match role {
                            CanvasHeaderRole::Column => CanvasHeaderRole::Column,
                            CanvasHeaderRole::Row => CanvasHeaderRole::Row,
                            CanvasHeaderRole::RowTitle => CanvasHeaderRole::RowTitle,
                        },
                        declaration,
                    })
                })
            }),
        )
    }

    fn prepare_authored_guides(
        &self,
        slots: &mut [Option<CanvasAnchor>],
        theme: &ResolvedTheme,
        prefix_address: &crate::layout::ComponentAddress,
        operation: &crate::font::canonical::OperationContext,
        level: usize,
    ) -> Result<(), Error> {
        for (index, slot) in slots.iter_mut().enumerate() {
            crate::operation::check()?;
            let anchor = match self.placements.payload(index) {
                Some(placement::Payload::Legend(legend)) => match legend.source() {
                    crate::guides::LegendSource::Groups(groups) => Some(CanvasAnchor::Guide(
                        Box::new(guide_panel::GuidePanel::authored(
                            self.placements
                                .owner_container_address_prefixed(prefix_address, index)?,
                            self.placements.owner_origin(index),
                            Some(level),
                            groups,
                            theme,
                            self.labels.as_ref(),
                            operation,
                        )?),
                    )),
                    crate::guides::LegendSource::Shared | crate::guides::LegendSource::Panel(_) => {
                        None
                    }
                },
                Some(placement::Payload::Symbol(symbol)) => Some(CanvasAnchor::Guide(Box::new(
                    guide_panel::GuidePanel::symbol(
                        self.placements
                            .owner_container_address_prefixed(prefix_address, index)?,
                        symbol,
                        theme,
                        operation,
                    )?,
                ))),
                _ => None,
            };
            if let Some(anchor) = anchor {
                *slot = Some(anchor);
            }
        }
        Ok(())
    }

    fn prepare_level_guides(
        &self,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
        root: &ResolvedTheme,
        prefix_path: &crate::layout::PanelPath,
        operation: &crate::font::canonical::OperationContext,
        level: usize,
    ) -> Result<Option<Arc<PreparedGuide>>, Error> {
        self.prepare_color_domains(registry, slots)?;
        let continuous = self.prepare_continuous_shared_guide(registry, slots, operation, level)?;
        if let Some(descriptor) = &continuous {
            self.install_shared_continuous_domain(registry, slots, descriptor)?;
        }
        self.prepare_discrete_guides(registry, slots, root, prefix_path, operation, level)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "nested Canvas registration receives the shared registry and full ancestor prefix"
    )]
    fn prepare_registrations<'src>(
        &'src self,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
        registry: &mut crate::orchestrator::registration::PlotRegistryBuilder<'src>,
        root: &ResolvedTheme,
        appearances: Vec<Option<ResolvedTheme>>,
        prefix_path: &crate::layout::PanelPath,
        prefix_address: &crate::layout::ComponentAddress,
        root_id: &crate::data::InstanceId,
        ancestors: &crate::elements::AncestorChain,
        level: usize,
        scale_plan: &scale::CanvasScalePlan,
    ) -> Result<PreparedCanvasInteriors, Error> {
        let PreparedCanvasInteriors {
            mut topology,
            borrowed_axes,
            grid_plots,
            inset_parents,
        } = self.prepare_interiors(
            stage,
            registry,
            appearances,
            prefix_path,
            prefix_address,
            root_id,
            ancestors,
            level,
            scale_plan,
        )?;
        topology.headers = self.prepared_headers()?;
        let operation = stage.operation();
        self.prepare_authored_guides(&mut topology.slots, root, prefix_address, &operation, level)?;
        let descriptor = self.prepare_level_guides(
            registry,
            &topology.slots,
            root,
            prefix_path,
            &operation,
            level,
        )?;
        if let Some(descriptor) = descriptor {
            topology.shared_guide = Some(GuideSlot {
                descriptor,
                owner: prefix_address.child(crate::layout::AddressRole::CanvasSharedLegend, 0)?,
            });
        }
        Ok(PreparedCanvasInteriors {
            topology,
            borrowed_axes,
            grid_plots,
            inset_parents,
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "nested slot preparation combines the scoped base, shared callback cache and frozen paint context"
    )]
    fn prepare_captured_slot_placements(
        &self,
        scope: CanvasScope<'_, '_>,
        context: &CapturedSlotPlacementContext<'_>,
    ) -> Result<Vec<PreparedCanvasSlotPlacement>, Error> {
        let mut prepared = Vec::new();
        if self.slot_placements.is_empty() {
            return Ok(prepared);
        }
        let prefix = scope.prefix_path();
        let projections = context.projections.ok_or_else(|| {
            Error::Render("nested Canvas slot placement projections missing".into())
        })?;
        let root_canvas = match scope.root.source {
            RootSource::Canvas(canvas) => canvas,
            RootSource::Plot(_) => unreachable!("Canvas scope on a Plot root"),
        };
        let builds = scope.root.operation.legend_builds.clone();
        for (index, placement) in self.slot_placements.iter().enumerate() {
            crate::operation::checkpoint()?;
            let (local_owner, row, column) = placement.slot_borrow()?;
            let full_owner = prefix.prefixed(local_owner);
            let (_, theme) = root_canvas.resolve_reserved_slot(&full_owner, row, column)?;
            let fallback;
            let parent_theme = if let Some(theme) = theme {
                theme
            } else {
                fallback = Theme::publication();
                &fallback
            };
            let prepare_with = |base: &ScopedPlacementBase<'_, '_>| -> Result<crate::composition::PlacedContent, Error> {
                placement
                    .clone()
                    .prepare(
                        |reference| {
                            let (owner, row, column) = reference.reservation_slot().ok_or_else(|| {
                                Error::Data(
                                    "an editable Canvas placement must borrow a reserved slot"
                                        .into(),
                                )
                            })?;
                            let owner = prefix.prefixed(owner);
                            let target = crate::layout::RectRef::slot(row, column)
                                .slot_owner(owner)?;
                            context.report.rect(&target)
                        },
                        Some(parent_theme),
                        Some(base as &dyn crate::elements::drawn::PlacementBase),
                        &builds,
                    )
                    .map_err(|error| {
                        error.with_prefix(&format!(
                            "nested Canvas slot placement {index} at {prefix:?}"
                        ))
                    })
            };
            let guard = if placement.live_element_ref().is_some() {
                Some(
                    scope
                        .root
                        .operation
                        .drawn_collector
                        .lock()
                        .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?,
                )
            } else {
                None
            };
            let entries = guard.as_ref().map(|guard| guard.entries());
            let fonts = if entries.is_some() {
                Some(context.fonts.ok_or_else(|| {
                    Error::Render("nested drawn-ref placement is missing retained fonts".into())
                })?)
            } else {
                None
            };
            let base = ScopedPlacementBase {
                scope,
                report: context.report,
                prefix: &prefix,
                panels: context.panels,
                projections,
                entries,
                fonts,
            };
            let placed_content = prepare_with(&base)?;
            if placed_content.is_empty() {
                continue;
            }
            let owner = context
                .report
                .canonical_panel(&full_owner)?
                .panel(row, column);
            let role = if placed_content.is_frozen() {
                PaintRole::FrozenPanel
            } else {
                PaintRole::ImagePanel
            };
            crate::data::source::reserve_source(&mut prepared, 1)?;
            prepared.push(PreparedCanvasSlotPlacement {
                owner,
                role,
                content: placed_content,
            });
        }
        Ok(prepared)
    }

    pub(crate) fn check_recipe_science(&self) -> crate::Result<()> {
        self.root_size.validate()?;
        let (root, appearances) = resolve_appearances(
            self.get_theme().or(self.get_default_theme()),
            &self.placements,
            &self.guide_text_layouts,
        )?;
        if self.placements.slots().next().is_some() || self.placements.has_free_panels() {
            let nodes = collect_canvas_nodes(self)?;
            self.validate_structure_local()?;
            let mut scale_plan = scale::CanvasScalePlan::prepare(&nodes)?;
            let mut appearance_levels = Vec::new();
            crate::layout::fit::reserve(
                &mut appearance_levels,
                nodes.len(),
                "Canvas scale appearances",
            )?;
            appearance_levels.push(appearances.clone());
            for _ in 1..nodes.len() {
                appearance_levels.push(Vec::new());
            }
            scale_plan.resolve_categorical_defaults(&appearance_levels)?;
            crate::layout::kernel::prepare_only(|stage| {
                let mut registry = crate::orchestrator::registration::PlotRegistryBuilder::new(
                    stage.operation().root_identity(),
                );
                let PreparedCanvasInteriors {
                    mut topology,
                    borrowed_axes,
                    grid_plots,
                    ..
                } = self.prepare_registrations(
                    stage,
                    &mut registry,
                    &root,
                    appearances,
                    &crate::layout::PanelPath::root(),
                    &crate::layout::ComponentAddress::root(),
                    &self.placements.root_id,
                    &crate::elements::AncestorChain::EMPTY,
                    0,
                    &scale_plan,
                )?;
                let mut plots = registry.finish()?;
                let mut insets = crate::orchestrator::insets::PreparedInsets::default();
                self.resolve_borrowed_references(
                    &mut plots,
                    &mut topology,
                    &mut insets,
                    &borrowed_axes,
                    &grid_plots,
                )?;
                Ok(())
            })?;
        }
        let mut fallback = None;
        for placement in self.slot_placements.iter() {
            let (owner, row, column) = placement.slot_borrow()?;
            let (_, effective) = self.resolve_reserved_slot(owner, row, column)?;
            let parent = match effective {
                Some(theme) => theme,
                None => fallback.get_or_insert_with(Theme::publication),
            };
            placement.check_recipe_science(Some(parent))?;
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one preparation pass registers all nested Canvas levels, shared fonts and intrinsics"
    )]
    pub(crate) fn prepare_root<'src>(
        &'src self,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<Root<'src>, Error> {
        let nodes = collect_canvas_nodes(self)?;
        let mut themes = Vec::new();
        let mut appearances = Vec::new();
        crate::layout::fit::reserve(&mut themes, nodes.len(), "Canvas level themes")?;
        crate::layout::fit::reserve(&mut appearances, nodes.len(), "Canvas level appearances")?;
        for node in &nodes {
            let (theme, plots) = resolve_appearances(
                node.effective_theme,
                &node.canvas.placements,
                &node.canvas.guide_text_layouts,
            )?;
            themes.push(theme);
            appearances.push(plots);
        }
        let text = crate::text::TextService::default();
        let bands = self.validate_structure_local()?;
        for node in nodes.iter().skip(1) {
            node.canvas.validate_structure_local()?;
        }
        let mut scale_plan = scale::CanvasScalePlan::prepare(&nodes)?;
        scale_plan.resolve_categorical_defaults(&appearances)?;
        let level_routes = guide_panel::resolve_legend_routes(&nodes)?;
        let mut registry = crate::orchestrator::registration::PlotRegistryBuilder::new(
            stage.operation().root_identity(),
        );
        let mut topologies = Vec::new();
        let mut pending_refs = Vec::new();
        let mut inset_parents = Vec::new();
        crate::layout::fit::reserve(&mut topologies, nodes.len(), "Canvas level topologies")?;
        crate::layout::fit::reserve(&mut pending_refs, nodes.len(), "Canvas borrowed references")?;
        for (index, node) in nodes.iter().enumerate() {
            let child_appearances = std::mem::take(&mut appearances[index]);
            let PreparedCanvasInteriors {
                mut topology,
                borrowed_axes,
                grid_plots,
                inset_parents: mut node_inset_parents,
            } = node.canvas.prepare_interiors(
                stage,
                &mut registry,
                child_appearances,
                &node.prefix_path,
                &node.prefix_address,
                &self.placements.root_id,
                &node.ancestors,
                index,
                &scale_plan,
            )?;
            topology.headers = node.canvas.prepared_headers()?;
            topologies.push(topology);
            pending_refs.push((borrowed_axes, grid_plots));
            if !node_inset_parents.is_empty() {
                crate::layout::fit::reserve_growth(
                    &mut inset_parents,
                    node_inset_parents.len(),
                    "Canvas inset parents",
                )?;
                inset_parents.append(&mut node_inset_parents);
            }
        }
        let operation = stage.operation();
        for (index, node) in nodes.iter().enumerate() {
            crate::operation::check()?;
            node.canvas.validate_continuous_shared_guide(
                &registry,
                &topologies[index].slots,
                &operation,
                index,
            )?;
        }
        for (index, node) in nodes.iter().enumerate() {
            crate::operation::check()?;
            let topology = &mut topologies[index];
            let descriptor = node.canvas.prepare_level_guides(
                &mut registry,
                &topology.slots,
                &themes[index],
                &node.prefix_path,
                &operation,
                index,
            )?;
            if let Some(descriptor) = descriptor {
                topology.shared_guide = Some(GuideSlot {
                    descriptor,
                    owner: node
                        .prefix_address
                        .child(crate::layout::AddressRole::CanvasSharedLegend, 0)?,
                });
            }
        }
        for (index, node) in nodes.iter().enumerate() {
            crate::operation::check()?;
            node.canvas.prepare_authored_guides(
                &mut topologies[index].slots,
                &themes[index],
                &node.prefix_address,
                &operation,
                index,
            )?;
        }
        let mut insets = crate::orchestrator::insets::PreparedInsets::default();
        for id in inset_parents {
            crate::operation::checkpoint()?;
            let source = registry.panels[id.slot].source;
            let (parent_occurrence, parent_address, parent_appearance, render_name) = {
                let registered = &registry.panels[id.slot];
                (
                    registered.scope.occurrence.clone(),
                    registered.scope.address.clone(),
                    registered.appearance.clone(),
                    registered.scope.render_name.clone(),
                )
            };
            crate::orchestrator::insets::prepare_children(
                &id,
                source,
                &parent_occurrence,
                &parent_address,
                &parent_appearance,
                render_name.as_deref(),
                &mut registry,
                &operation,
                &mut insets,
            )?;
        }
        let mut plots = registry.finish()?;
        axis::resolve_all_borrowed_references(
            &nodes,
            &mut plots,
            &mut topologies,
            &mut insets,
            &pending_refs,
        )?;
        crate::orchestrator::insets::validate_standalone_inset_grid_lines(&insets, &mut plots)?;
        let scientific_results = crate::orchestrator::science::collect(&plots, &operation)?;
        let plot_intrinsics = crate::data::source::collect_source(plots.iter().map(|plot| {
            Ok((
                plot.scope.id.clone(),
                crate::orchestrator::root::PlotIntrinsics::for_kind(plot.kind()),
            ))
        }))?;
        for (registered, (_, intrinsic)) in plots.iter().zip(&plot_intrinsics) {
            crate::operation::check()?;
            let rails = crate::canvas::plot_rail::PlotRailSet::prepare(
                registered.source,
                registered,
                &operation,
            )?;
            intrinsic.set_rails(rails)?;
        }
        let mut requirements = Vec::new();
        for (index, node) in nodes.iter().enumerate() {
            let topology = &topologies[index];
            let request = crate::text::TextRequestContext::new(&themes[index], &text);
            node.canvas.foundational_text_requirements(
                &request,
                &plots,
                &plot_intrinsics,
                &topology.slots,
                topology.shared_guide.as_ref(),
                &node.prefix_address,
                stage,
                &mut requirements,
            )?;
        }
        crate::orchestrator::insets::append_text_requirements(
            &insets,
            &plots,
            &plot_intrinsics,
            &text,
            &mut requirements,
            stage,
        )?;
        let census = text.prepare_font_environment_from_requirements(
            requirements,
            stage,
            "prepared canvas text census",
        )?;
        let mut intrinsics_results = Vec::new();
        crate::layout::fit::reserve(
            &mut intrinsics_results,
            nodes.len(),
            "Canvas level intrinsics",
        )?;
        let nested_request = if self.root_size.exact_size().is_some() {
            self.root_size
        } else {
            crate::layout::RootRequest::Natural
        };
        for (index, node) in nodes.iter().enumerate() {
            let topology = &topologies[index];
            let request = crate::text::TextRequestContext::new(&themes[index], &text);
            let sizing_request = if index == 0 {
                self.root_size
            } else {
                nested_request
            };
            intrinsics_results.push(node.canvas.prepare_intrinsics(
                &request,
                &plots,
                &topology.slots,
                &plot_intrinsics,
                &operation,
                index,
                sizing_request,
            )?);
        }
        crate::orchestrator::insets::prepare_plot_intrinsics_for_insets(
            &insets,
            &plots,
            &plot_intrinsics,
            &text,
            &operation,
        )?;
        crate::orchestrator::insets::prepare_root_text_intrinsics(&mut insets, &plots, &text)?;
        guide_panel::install_legend_routes(level_routes, &mut topologies, &plots, &nodes)?;
        let mut nodes_iter = nodes.into_iter();
        let mut themes_iter = themes.into_iter();
        let mut topologies_iter = topologies.into_iter();
        let mut intrinsics_iter = intrinsics_results.into_iter();
        let root_node = nodes_iter.next().expect("root Canvas node");
        let root_appearance = themes_iter.next().expect("root Canvas theme");
        let mut root_topology = topologies_iter.next().expect("root Canvas topology");
        let (root_text, panels, prose) = intrinsics_iter.next().expect("root Canvas intrinsics");
        let ids = |groups: &[Vec<usize>]| {
            crate::data::source::collect_source(groups.iter().map(|group| {
                crate::data::source::collect_source(group.iter().map(|&index| {
                    let Some(CanvasAnchor::Plot(id)) = &root_topology.slots[index] else {
                        unreachable!("validated Canvas group member")
                    };
                    Ok(id.clone())
                }))
            }))
        };
        let category_bands = ids(&bands)?;
        root_topology.category_bands = category_bands;
        let mut nested_canvases = Vec::new();
        crate::layout::fit::reserve(
            &mut nested_canvases,
            nodes_iter.len(),
            "nested Canvas levels",
        )?;
        for (offset, (((node, theme), topology), (child_root_text, child_panels, child_prose))) in
            nodes_iter
                .zip(themes_iter)
                .zip(topologies_iter)
                .zip(intrinsics_iter)
                .enumerate()
        {
            nested_canvases.push(PreparedCanvasLevel {
                id: offset + 1,
                canvas: node.canvas,
                prefix_path: node.prefix_path,
                prefix_address: node.prefix_address,
                ancestors: node.ancestors,
                theme,
                composition: PreparedComposition::Canvas(topology),
                children: nested_child_ids(&node.children),
                panels: child_panels,
                prose: child_prose,
                root_text: child_root_text,
            });
        }
        let canvas_children = nested_child_ids(&root_node.children);
        Ok(Root {
            source: RootSource::Canvas(self),
            identity: operation.root_identity(),
            operation,
            next_candidate: std::cell::Cell::new(0),
            root_appearance,
            plots,
            scientific_results,
            composition: PreparedComposition::Canvas(root_topology),
            census,
            root_text,
            text,
            plot_intrinsics,
            composition_intrinsics: CompositionIntrinsics::Canvas { panels, prose },
            insets,
            nested_canvases,
            canvas_children,
            caches: std::cell::RefCell::new(crate::orchestrator::root::RootLayoutCaches::new(
                crate::decorations::plan::children::ChildPlans::canvas(),
            )),
        })
    }

    pub(crate) fn measure_root(
        &self,
        root: &Root<'_>,
        requested: crate::layout::RootRequest,
        round: &mut crate::layout::kernel::FeedbackRound,
        children: &mut crate::decorations::plan::children::ChildPlans,
        heights: &mut sizing::HeightMeasurements,
        insets: &mut crate::orchestrator::insets::MeasuredInsets,
    ) -> Result<MeasuredOwnedPlan, Error> {
        let scope = CanvasScope::root(root);
        let assigned = sizing::measure(scope, requested, round, heights)?;
        if let Some(guide) = scope.canvas_guide() {
            round.observe_guide(guide)?;
        }
        root.root_text
            .check_width(assigned.layout_dimensions()?.0 - 32.0, &FitScope::root())
            .map_err(crate::layout::fit::PlanError::into_error)?;
        #[cfg(test)]
        let backend_begins =
            crate::render::geometry::GEOMETRY_BACKEND_BEGINS.with(std::cell::Cell::get);
        let measurement = root.assignment_factory().assign(assigned);
        let plan = self.build_canvas_plan(
            scope,
            measurement,
            round,
            children,
            self.root_size.automatic_height(),
            Some(heights),
            insets,
        )?;
        #[cfg(test)]
        assert_eq!(
            crate::render::geometry::GEOMETRY_BACKEND_BEGINS.with(std::cell::Cell::get),
            backend_begins,
            "Canvas measurement must not open a backend",
        );
        Ok(plan)
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::type_complexity,
        reason = "one prepared root and both cell-intrinsic inventories are retained before parent allocation"
    )]
    fn prepare_intrinsics(
        &self,
        request: &crate::text::TextRequestContext<'_, '_>,
        plots: &[crate::orchestrator::registration::PlotRegistration<'_>],
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
        intrinsics: &[(
            crate::orchestrator::registration::PlotOccurrenceId,
            crate::orchestrator::root::PlotIntrinsics,
        )],
        operation: &crate::font::canonical::OperationContext,
        level: usize,
        sizing_request: crate::layout::RootRequest,
    ) -> Result<
        (
            crate::decorations::title_block::plan::RootTitleBlockIntrinsics,
            Vec<Option<PanelIntrinsics>>,
            Vec<(
                PlotOccurrenceId,
                crate::decorations::title_block::plan::RootTitleBlockIntrinsics,
            )>,
        ),
        Error,
    > {
        // All summaries use the prepared labels and the actual owner theme,
        // after the font census and before any parent allocation or child probe.
        for index in 0..slots.len() {
            if let Some(registered) = plot_at(plots, slots, index) {
                crate::layout::interior::InteriorRoute::classify(registered.source.kind())
                    .validate(registered.source)?;
                let inputs = crate::orchestrator::root::PlotIntrinsicInputs {
                    registered,
                    request: crate::text::TextRequestContext::new(
                        &registered.appearance,
                        request.text,
                    ),
                    operation,
                    diagnostic_scope: registered.scope.render_name.as_deref(),
                    y_visible: registered.policy.axis_text.tick_labels[1],
                };
                crate::orchestrator::root::prepare_plot_rail_intrinsics(
                    &intrinsics[registered.scope.id.slot].1,
                    &inputs,
                )?;
                if registered.axes.coordinate().is_none() {
                    continue;
                }
                crate::orchestrator::root::prepare_plot_intrinsics(
                    &intrinsics[registered.scope.id.slot].1,
                    &inputs,
                )?;
            }
        }
        let panels = crate::data::source::collect_source((0..slots.len()).map(|index| {
            Ok(if let Some(CanvasAnchor::Axis(anchor)) = &slots[index] {
                let axis = self.placements.axis(index).expect("prepared axis");
                let intrinsic = match anchor {
                    crate::orchestrator::root::PreparedAxisAnchor::Standalone(categories) => axis
                        .intrinsics_for_owner(
                        request,
                        categories,
                        sizing_request,
                        operation,
                        &crate::coordinates::AxisSource::owner(
                            self.placements.owner_origin(index),
                            axis::axis_numeric_scope(level, index)?,
                            level,
                        ),
                    )?,
                    crate::orchestrator::root::PreparedAxisAnchor::Borrowed(target) => {
                        let supplier = plots
                            .get(target.source_slot)
                            .expect("resolved borrowed axis source");
                        axis.borrowed_intrinsics(request, supplier, target.side, sizing_request)?
                    }
                };
                Some(PanelIntrinsics::Axis(intrinsic))
            } else if let Some(panel) = self.placements.text(index) {
                Some(PanelIntrinsics::Text(
                    text_panel::TextPanelIntrinsics::prepare(panel.as_ref(), request)?,
                ))
            } else if let Some(element) = self.placements.element(index) {
                Some(PanelIntrinsics::Element(
                    element_panel::ElementPanelIntrinsics::prepare(element, request, operation)?,
                ))
            } else {
                None
            })
        }))?;
        let mut plot_titles = Vec::new();
        crate::layout::fit::reserve(
            &mut plot_titles,
            self.placements.len(),
            "Canvas Plot text intrinsics",
        )?;

        for (index, plot) in self.placements.plots().enumerate() {
            if let Some(plot) = plot {
                let mut scope = String::new();
                crate::data::source::reserve_source_string(&mut scope, 32)?;
                write!(scope, "panel-{index}").expect("reserved Canvas scope");
                let registered = plot_at(plots, slots, index).expect("configured Canvas Plot");
                let summary =
                    crate::decorations::title_block::plan::RootTitleBlockPlan::intrinsic_widths(
                        &crate::text::TextRequestContext::new(&registered.appearance, request.text),
                        plot.prose(),
                        Some(&scope),
                    )?;
                plot_titles.push((registered.scope.id.clone(), summary));
            }
        }
        let root = crate::decorations::title_block::plan::RootTitleBlockPlan::intrinsic_widths(
            request,
            self.prose(),
            None,
        )?;
        Ok((root, panels, plot_titles))
    }

    #[expect(
        clippy::too_many_lines,
        clippy::too_many_arguments,
        reason = "the Canvas census keeps canonical root, composition, and panel preorder explicit"
    )]
    fn foundational_text_requirements(
        &self,
        request: &crate::text::TextRequestContext<'_, '_>,
        plots: &[crate::orchestrator::registration::PlotRegistration<'_>],
        plot_intrinsics: &[(
            crate::orchestrator::registration::PlotOccurrenceId,
            crate::orchestrator::root::PlotIntrinsics,
        )],
        slots: &[Option<crate::orchestrator::root::CanvasAnchor>],
        shared_guide: Option<&GuideSlot>,
        prefix_address: &crate::layout::ComponentAddress,
        prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
        requirements: &mut Vec<crate::layout::PreparedTextRequirement>,
    ) -> Result<(), Error> {
        let root = prefix_address.clone();
        for (source, role, address_role, appearance) in [
            (
                self.title.provided(),
                crate::layout::PreparedTextRole::Title,
                crate::layout::AddressRole::RootTitle,
                &request.typography.root.title,
            ),
            (
                self.subtitle.provided(),
                crate::layout::PreparedTextRole::Subtitle,
                crate::layout::AddressRole::RootSubtitle,
                &request.typography.root.subtitle,
            ),
            (
                self.caption.provided(),
                crate::layout::PreparedTextRole::Caption,
                crate::layout::AddressRole::RootCaption,
                &request.typography.root.caption,
            ),
        ] {
            if let Some(source) = source {
                let address = root.child(address_role, 0)?;
                crate::layout::PreparedTextRequirement::push_authored(
                    requirements,
                    address,
                    role,
                    Some(source),
                    appearance,
                    true,
                    Some(prepared_stage),
                )?;
            }
        }

        if let Some(guide) = shared_guide {
            guide.descriptor.append_requirements(
                requirements,
                request,
                &guide.owner,
                Some(prepared_stage),
            )?;
        }
        let composition_title = &request.typography.composition.composition_header;
        for (index, header) in self.column_headers.iter().enumerate() {
            let address = root.child(
                crate::layout::AddressRole::CanvasHeader,
                u32::try_from(index).map_err(|_| {
                    Error::Render("canvas column-header census index overflowed".into())
                })?,
            )?;
            crate::layout::PreparedTextRequirement::push_authored(
                requirements,
                address,
                crate::layout::PreparedTextRole::Header,
                Some(&header.text),
                composition_title,
                false,
                Some(prepared_stage),
            )?;
        }
        for (index, header) in self.row_headers.iter().enumerate() {
            let ordinal = self
                .column_headers
                .len()
                .checked_add(index)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| Error::Render("canvas row-header census index overflowed".into()))?;
            let address = root.child(crate::layout::AddressRole::CanvasHeader, ordinal)?;
            crate::layout::PreparedTextRequirement::push_authored(
                requirements,
                address,
                crate::layout::PreparedTextRole::Header,
                Some(&header.text),
                composition_title,
                false,
                Some(prepared_stage),
            )?;
        }
        for (index, title) in self.row_titles.iter().enumerate() {
            let address = root.child(
                crate::layout::AddressRole::CanvasRowTitle,
                u32::try_from(index).map_err(|_| {
                    Error::Render("canvas row-title census index overflowed".into())
                })?,
            )?;
            crate::layout::PreparedTextRequirement::push_authored(
                requirements,
                address,
                crate::layout::PreparedTextRole::Header,
                Some(&title.text),
                composition_title,
                false,
                Some(prepared_stage),
            )?;
        }
        for (index, panel) in self.placements.texts().enumerate() {
            if let Some(CanvasAnchor::Axis(anchor)) = &slots[index] {
                let axis = self.placements.axis(index).expect("prepared axis");
                let cell = self
                    .placements
                    .owner_container_address_prefixed(&root, index)?;
                match anchor {
                    crate::orchestrator::root::PreparedAxisAnchor::Standalone(categories) => {
                        axis.census(&cell, request, categories, requirements, prepared_stage)?;
                    }
                    crate::orchestrator::root::PreparedAxisAnchor::Borrowed(target) => {
                        let supplier = plots
                            .get(target.source_slot)
                            .expect("resolved borrowed axis source");
                        axis.census_borrowed(
                            &cell,
                            request,
                            supplier,
                            target.side,
                            requirements,
                            prepared_stage,
                        )?;
                    }
                }
            } else if let Some(CanvasAnchor::Guide(guide)) = &slots[index] {
                guide.slot.descriptor.append_requirements(
                    requirements,
                    request,
                    &guide.slot.owner,
                    Some(prepared_stage),
                )?;
            } else if let Some(element) = self.placements.element(index) {
                let owner = self
                    .placements
                    .owner_container_address_prefixed(&root, index)?;
                crate::orchestrator::elements_draw::collect_local_authored_layer_text_requirements(
                    &element.layer,
                    request.theme,
                    &owner,
                    requirements,
                    prepared_stage,
                )?;
            }
            let Some(panel) = panel else { continue };
            panel.as_ref().append_census_requirements(
                request,
                &root,
                index,
                requirements,
                prepared_stage,
            )?;
        }

        for (index, plot) in self.placements.plots().enumerate() {
            let Some(plot) = plot else { continue };

            let registered =
                plot_at(plots, slots, index).expect("configured canvas panel has a resolved theme");
            let theme = &crate::text::TextRequestContext::new(&registered.appearance, request.text);
            let cell = self.placements.owner_address_prefixed(&root, index)?;
            let filter_point_label_x_to_limits = !self.range_group_contains(index);
            let intrinsic = plot_intrinsics
                .get(registered.scope.id.slot)
                .filter(|(id, _)| id == &registered.scope.id)
                .map(|(_, intrinsic)| intrinsic)
                .ok_or_else(|| Error::Render("prepared plot intrinsic scope missing".into()))?;
            let rails = intrinsic.rail_set().ok_or_else(|| {
                Error::Render("Plot component rail declarations were not prepared".into())
            })?;
            crate::layout::PreparedTextRequirement::append_plot(
                Some(std::slice::from_ref(registered)),
                registered.guide.descriptor.as_ref(),
                requirements,
                plot,
                plot.kind(),
                theme,
                &cell,
                true,
                filter_point_label_x_to_limits,
                true,
                Some(prepared_stage),
                Some(rails),
            )?;
        }
        crate::layout::PreparedTextRequirement::append_preference_metrics(
            requirements,
            request,
            &root,
            prepared_stage,
        )?;
        for (index, plot) in self.placements.plots().enumerate() {
            if plot.is_some() {
                let owner = self.placements.owner_address_prefixed(&root, index)?;
                crate::layout::PreparedTextRequirement::append_preference_metrics(
                    requirements,
                    &crate::text::TextRequestContext::new(
                        &plot_at(plots, slots, index)
                            .expect("configured Canvas Plot retains theme")
                            .appearance,
                        request.text,
                    ),
                    &owner,
                    prepared_stage,
                )?;
            }
        }
        Ok(())
    }

    fn wrap_canvas_attempt(
        measurement: RootAssignment,
        attempt: CanvasAttempt,
    ) -> Result<MeasuredOwnedPlan, Error> {
        let size = attempt
            .size
            .ok_or_else(|| Error::Render("top-level Canvas attempt has no root size".into()))?;
        Ok(MeasuredOwnedPlan {
            measurement,
            size,
            frame: std::sync::Arc::new(*attempt.frame),
            root_paint: attempt.root_paint,
            content: MeasuredRootContent::Canvas(Box::new(attempt.content)),
            inset_levels: Vec::new(),
            inset_roots: crate::orchestrator::insets::InsetRootIndex::default(),
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one Canvas plan owns root assignment, height caches and shared inset measurements"
    )]
    fn build_canvas_plan(
        &self,
        root: CanvasScope<'_, '_>,
        measurement: RootAssignment,
        round: &mut crate::layout::kernel::FeedbackRound,
        children: &mut crate::decorations::plan::children::ChildPlans,
        content_sizing: bool,
        measurements: Option<&mut sizing::HeightMeasurements>,
        insets: &mut crate::orchestrator::insets::MeasuredInsets,
    ) -> Result<MeasuredOwnedPlan, Error> {
        use crate::layout::fit::FitOutcome;
        let assigned = measurement.measurement_size;
        let canvas_layout = self.prepare_canvas_frame(root, assigned, round)?;
        let outcome = Self::build_canvas_attempt(
            root,
            measurement.clone(),
            &canvas_layout,
            content_sizing,
            round,
            children,
            measurements,
            insets,
        )?;
        match outcome {
            FitOutcome::Measured(attempt) => Self::wrap_canvas_attempt(measurement, attempt),
            FitOutcome::Miss(reason) => Err(reason.into_error()),
        }
    }

    fn prepare_canvas_frame(
        &self,
        root: CanvasScope<'_, '_>,
        assigned: crate::layout::RootSize,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<RootFramePlan, Error> {
        let (width, height) = assigned.layout_dimensions()?;
        let outer = PixelRect::new(0.0, width, 0.0, height);
        self.prepare_canvas_frame_at(root, outer, round)
    }

    fn prepare_canvas_frame_at(
        &self,
        root: CanvasScope<'_, '_>,
        outer: PixelRect,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<RootFramePlan, Error> {
        let request = root.request();
        let fit_scope = FitScope::new(&root.prefix_address(), 0);
        let canvas_layout = RootFramePlan::measure_in(
            outer,
            &request,
            self.prose(),
            crate::decorations::title_block::plan::RootAlignments::resolve(
                &request,
                self.prose_alignments(),
                [None; 2],
            ),
            (
                crate::layout::canvas::MINIMUM_PANEL_SPAN,
                crate::layout::canvas::MINIMUM_PANEL_SPAN,
            ),
            &fit_scope,
        )
        .map_err(crate::layout::fit::PlanError::into_error)?;
        round.observe_canvas(&canvas_layout)?;
        for (index, source) in self.placements.plots().enumerate() {
            let Some(source) = source else { continue };
            if let Some(registered) = root.canvas_plot(index) {
                crate::layout::interior::InteriorRoute::classify(registered.source.kind())
                    .validate(source)?;
            }
        }
        Ok(canvas_layout)
    }

    /// Retain the parent reduction and its finite-domain error at the original
    /// coordination boundary. Assignments consume these same real members.
    fn coordinate_domains(
        &self,
        root: CanvasScope<'_, '_>,
        round: &crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        let topology = root.canvas_topology();
        let mut x_domains = Vec::new();
        crate::data::source::reserve_source(&mut x_domains, topology.range_groups.len())?;
        for group in &topology.range_groups {
            x_domains.push(resolve_canvas_group_domain(
                root,
                group,
                0,
                crate::layout::kernel::FeedbackKind::AutomaticDomainX,
                round,
                "x",
            )?);
        }
        *topology.x_group_domains.lock().map_err(|_| {
            Error::Render("Canvas shared x domain cache synchronization failed".into())
        })? = x_domains;
        let mut y_domains = Vec::new();
        crate::data::source::reserve_source(&mut y_domains, topology.y_range_groups.len())?;
        for group in &topology.y_range_groups {
            y_domains.push(resolve_canvas_group_domain(
                root,
                group,
                1,
                crate::layout::kernel::FeedbackKind::AutomaticDomainY,
                round,
                "y",
            )?);
        }
        *topology.y_group_domains.lock().map_err(|_| {
            Error::Render("Canvas shared y domain cache synchronization failed".into())
        })? = y_domains;
        for (index, source) in self.placements.plots().enumerate() {
            if source.is_none() {
                continue;
            }
            let _ = root.owner_address(index)?;
        }
        Ok(())
    }

    fn update_shared_tick_spans(
        root: CanvasScope<'_, '_>,
        measurement: &crate::orchestrator::assignment::RootAssignment,
        cells: &[Option<PixelRect>],
        round: &crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        let topology = root.canvas_topology();
        if topology.x_tick_groups.is_empty()
            && topology.y_tick_groups.is_empty()
            && topology.secondary_tick_groups.is_empty()
        {
            return Ok(());
        }
        let mut actual = std::collections::HashMap::new();
        let mut primary = std::collections::HashMap::new();
        for group in &topology.x_tick_groups {
            let mut min: Option<f64> = None;
            for id in &group.members {
                if let Some(span) = actual_tick_span(
                    root,
                    measurement,
                    cells,
                    round,
                    id,
                    &AxisRef::X,
                    &mut actual,
                )? {
                    min = Some(min.map_or(span, |current| current.min(span)));
                }
            }
            if let Some(min) = min {
                for id in &group.members {
                    reserve_tick_span_entry(&mut primary, "shared x tick spans")?;
                    primary.insert((id.slot, 0), min);
                }
            }
        }
        for group in &topology.y_tick_groups {
            let mut min: Option<f64> = None;
            for id in &group.members {
                if let Some(span) = actual_tick_span(
                    root,
                    measurement,
                    cells,
                    round,
                    id,
                    &AxisRef::Y,
                    &mut actual,
                )? {
                    min = Some(min.map_or(span, |current| current.min(span)));
                }
            }
            if let Some(min) = min {
                for id in &group.members {
                    reserve_tick_span_entry(&mut primary, "shared y tick spans")?;
                    primary.insert((id.slot, 1), min);
                }
            }
        }
        *topology.tick_spans.lock().map_err(|_| {
            Error::Render("Canvas shared tick span cache synchronization failed".into())
        })? = primary;
        let mut secondary = std::collections::HashMap::new();
        for group in &topology.secondary_tick_groups {
            let mut min: Option<f64> = None;
            for id in &group.members {
                if let Some(span) = actual_tick_span(
                    root,
                    measurement,
                    cells,
                    round,
                    id,
                    &group.axis,
                    &mut actual,
                )? {
                    min = Some(min.map_or(span, |current| current.min(span)));
                }
            }
            if let Some(min) = min {
                for id in &group.members {
                    reserve_tick_span_entry(&mut secondary, "shared secondary tick spans")?;
                    secondary.insert((id.slot, group.axis.clone()), min);
                }
            }
        }
        *topology.secondary_tick_spans.lock().map_err(|_| {
            Error::Render("Canvas shared tick span cache synchronization failed".into())
        })? = secondary;
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "gutter probes consume assigned cells and the selected Shared residual allocation"
    )]
    fn complete_cell_gutters(
        &self,
        root: CanvasScope<'_, '_>,
        measurement: &RootAssignment,
        dimensions: PlotMeasureDimensions,
        cells: &[Option<PixelRect>],
        request: &crate::text::TextRequestContext<'_, '_>,
        children: &mut crate::decorations::plan::children::ChildPlans,
        round: &crate::layout::kernel::FeedbackRound,
        requirements: &mut [(usize, usize, EdgeSpaceRequirements)],
        shared_allocation: Option<GuideAllocation>,
    ) -> Result<FitOutcome<()>, Error> {
        Self::update_shared_tick_spans(root, measurement, cells, round)?;
        let grid_len = self.placements.grid_len();
        for GridSlot(index) in &root.canvas_topology().producers {
            let index = *index;
            if index >= grid_len {
                continue;
            }
            let Some(registered) = root.canvas_plot(index) else {
                continue;
            };
            let theme = &crate::text::TextRequestContext::new(&registered.appearance, request.text);
            let dependencies = root.consumed_guide_dependencies(
                index,
                cells[index].expect("configured owner assignment").width(),
                shared_allocation,
                round,
            )?;
            let guides = GuideConsumption {
                use_kind: root.canvas_guide_use(index, registered),
                dependencies: &dependencies,
                ..SUPPRESSED_GUIDES
            };
            let factory = root.plot_assignment_factory(measurement, &registered.scope.id)?;
            let entry = factory.assign(
                probe_allocation(
                    dimensions,
                    cells[index].expect("configured owner assignment"),
                    round,
                    &registered.scope.address,
                ),
                round,
                Some(MeasurementPhase::Probe),
            )?;
            let scope = FitScope::new(&registered.scope.address, 0);
            let context = factory.context(&entry, guides, &scope)?;
            let probe =
                match canvas_probe(&factory, &context, children, MeasurementPhase::Probe, round)? {
                    FitOutcome::Measured(probe) => probe,
                    FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
                };
            let Some(axes) = probe.axes.as_ref() else {
                if probe.decoration_mode == crate::spec::DecorationMode::SelfManaged {
                    continue;
                }
                return Err(Error::Render(
                    "Canvas probe is missing measured axes".into(),
                ));
            };
            let measured = EdgeSpaceRequirements::measure_header(axes, theme)
                .map_err(crate::layout::fit::PlanError::into_error)?;
            let target = &mut requirements[index].2;
            target.left = target.left.max(measured.left);
            target.right = target.right.max(measured.right);
            target.bottom = target.bottom.max(measured.bottom);
            target.top = target.top.max(measured.top);
        }
        Ok(FitOutcome::Measured(()))
    }

    fn push_pending_canvas<'a, 'src>(
        stack: &mut Vec<PendingCanvasLayout<'a, 'src>>,
        frame: PendingCanvasLayout<'a, 'src>,
    ) -> Result<(), Error> {
        crate::layout::fit::reserve_growth(stack, 1, "Canvas layout stack")?;
        stack.push(frame);
        Ok(())
    }

    fn reserve_shared_failure_cache(
        cache: &mut std::collections::HashMap<SharedContextKey, SharedFailureCacheEntry>,
    ) -> Result<(), Error> {
        crate::operation::check()?;
        cache.try_reserve(1).map_err(|error| {
            Error::Render(format!("Canvas shared guide failure cache allocation: {error}").into())
        })
    }

    fn rollback_canvas_measurements(
        measured_plots: &mut [Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>],
        measured_log: &mut Vec<(
            usize,
            Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>,
        )>,
        mark: usize,
    ) {
        while measured_log.len() > mark {
            if let Some((slot, previous)) = measured_log.pop() {
                measured_plots[slot] = previous;
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "retiring one failed embedded Shared trial restores its feedback, plan caches and measured plot marks"
    )]
    fn retire_shared_canvas_trial(
        shared: &mut PendingSharedLayout,
        marks: SharedTrialMarks,
        reason: FitFailure,
        checkpoint: Option<crate::layout::kernel::TrialCheckpoint>,
        round: &mut crate::layout::kernel::FeedbackRound,
        children: &mut crate::decorations::plan::children::ChildPlans,
        measurements: Option<&mut sizing::HeightMeasurements>,
        measured_plots: &mut [Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>],
        measured_log: &mut Vec<(
            usize,
            Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>,
        )>,
        insets: &mut crate::orchestrator::insets::MeasuredInsets,
    ) -> Result<(), Error> {
        use crate::layout::kernel::TrialOutcome;
        let outcome = if let Some(checkpoint) = checkpoint {
            round.record_failure(reason.clone())?;
            round.finish_trial(checkpoint)
        } else {
            TrialOutcome::Miss(reason.clone())
        };
        Self::rollback_canvas_measurements(measured_plots, measured_log, marks.measured);
        insets.rollback(marks.insets);
        children.rollback(marks.child_plans);
        if let Some(measurements) = measurements {
            measurements.rollback(marks.height);
        }
        let miss = match outcome {
            TrialOutcome::Miss(miss) => miss,
            TrialOutcome::Fit | TrialOutcome::Provisional => reason,
        };
        FitFailure::retain_least(&mut shared.first_miss, miss);
        shared.active = None;
        if shared.compact {
            shared.edge_index += 1;
            shared.compact = false;
            shared.compact_changes = true;
        } else {
            shared.compact = true;
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one failed Canvas frame restores its active trial or discards its partial attempt and cache entries"
    )]
    fn fail_canvas_attempt_frame(
        frame: &mut PendingCanvasLayout<'_, '_>,
        reason: FitFailure,
        finished_marks: Option<SharedTrialMarks>,
        round: &mut crate::layout::kernel::FeedbackRound,
        children: &mut crate::decorations::plan::children::ChildPlans,
        mut measurements: Option<&mut sizing::HeightMeasurements>,
        measured_plots: &mut [Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>],
        measured_log: &mut Vec<(
            usize,
            Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>,
        )>,
        insets: &mut crate::orchestrator::insets::MeasuredInsets,
    ) -> Result<Option<(FitFailure, u8)>, Error> {
        if let Some(shared) = frame.shared.as_mut() {
            let active = if let Some(marks) = finished_marks {
                Some((marks, None))
            } else if let Some(active) = shared.active.take() {
                let ActiveSharedTrial {
                    checkpoint,
                    choice: _,
                    marks,
                } = active;
                Some((marks, Some(checkpoint)))
            } else {
                None
            };
            if let Some((marks, checkpoint)) = active {
                Self::retire_shared_canvas_trial(
                    shared,
                    marks,
                    reason,
                    checkpoint,
                    round,
                    children,
                    measurements.as_deref_mut(),
                    measured_plots,
                    measured_log,
                    insets,
                )?;
                frame.reset_attempt();
                return Ok(None);
            }
        }
        Self::rollback_canvas_measurements(measured_plots, measured_log, frame.entry_measured_mark);
        insets.rollback(frame.entry_inset_mark);
        children.rollback(frame.entry_child_plans_mark);
        if let Some(measurements) = measurements {
            measurements.rollback(frame.entry_height_mark);
        }
        let parity_mask = frame.parity_sensitive;
        frame.reset_attempt();
        Ok(Some((reason, parity_mask)))
    }

    #[expect(
        clippy::too_many_lines,
        clippy::too_many_arguments,
        reason = "one iterative Canvas layout driver owns every level's layout and shared-guide trials without recursive stack growth"
    )]
    fn build_canvas_attempt<'a, 'src>(
        root: CanvasScope<'a, 'src>,
        measurement: RootAssignment,
        initial_frame: &RootFramePlan,
        content_sizing: bool,
        round: &mut crate::layout::kernel::FeedbackRound,
        children: &mut crate::decorations::plan::children::ChildPlans,
        mut measurements: Option<&mut sizing::HeightMeasurements>,
        insets: &mut crate::orchestrator::insets::MeasuredInsets,
    ) -> Result<crate::layout::fit::FitOutcome<CanvasAttempt>, Error> {
        use crate::layout::fit::FitOutcome;
        use crate::layout::kernel::TrialOutcome;
        const LEGEND_EDGES: [crate::guides::LegendPosition; 4] = [
            crate::guides::LegendPosition::OutsideRight,
            crate::guides::LegendPosition::OutsideTop,
            crate::guides::LegendPosition::OutsideBottom,
            crate::guides::LegendPosition::OutsideLeft,
        ];
        let mut stack: Vec<PendingCanvasLayout<'a, 'src>> = Vec::new();
        crate::layout::fit::reserve(&mut stack, 4, "Canvas layout levels")?;
        let track_plots = root.canvas_topology().cross_level_borrows
            || root
                .nested_canvases
                .iter()
                .any(|level| level.topology().cross_level_borrows);
        let mut measured_plots: Vec<Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>> =
            Vec::new();
        if track_plots {
            crate::layout::fit::reserve(
                &mut measured_plots,
                root.plots.len(),
                "Canvas cross-level borrowed plots",
            )?;
            measured_plots.resize_with(root.plots.len(), || None);
        }
        let mut measured_log: Vec<(
            usize,
            Option<Arc<crate::decorations::plan::MeasuredPlotPlan>>,
        )> = Vec::new();
        let mut exhausted_shared: std::collections::HashMap<
            SharedContextKey,
            SharedFailureCacheEntry,
        > = std::collections::HashMap::new();
        let entry_child_plans_mark = children.checkpoint();
        let entry_height_mark = measurements.as_ref().map_or(0, |value| value.checkpoint());
        let body_probes = if root.canvas_topology().shared_guide.is_some() {
            Self::preflight_shared_legend(
                root,
                &measurement,
                initial_frame.panel_box,
                children,
                round,
            )?
        } else {
            Vec::new()
        };
        let entry_inset_mark = insets.mark();
        Self::push_pending_canvas(
            &mut stack,
            PendingCanvasLayout::new(
                root,
                measurement,
                initial_frame,
                body_probes,
                content_sizing,
                None,
                0,
                entry_inset_mark,
                entry_child_plans_mark,
                entry_height_mark,
            ),
        )?;
        let mut pending_failure: Option<(FitFailure, u8)> = None;
        let result = 'layout: loop {
            crate::operation::check()?;
            if let Some((mut failure, mut failure_parity)) = pending_failure.take() {
                loop {
                    let Some(mut frame) = stack.pop() else {
                        break 'layout FitOutcome::Miss(failure);
                    };
                    frame.parity_sensitive |= failure_parity;
                    match Self::fail_canvas_attempt_frame(
                        &mut frame,
                        failure,
                        None,
                        round,
                        children,
                        measurements.as_deref_mut(),
                        &mut measured_plots,
                        &mut measured_log,
                        insets,
                    )? {
                        None => {
                            Self::push_pending_canvas(&mut stack, frame)?;
                            break;
                        }
                        Some((propagated, propagated_parity)) => {
                            failure = propagated;
                            failure_parity = propagated_parity;
                        }
                    }
                }
                continue 'layout;
            }
            let Some(mut frame) = stack.pop() else {
                return Err(Error::Render(
                    "Canvas layout stack ended unexpectedly".into(),
                ));
            };
            let frame_context = if let Some(shared) = frame.shared.as_ref() {
                Some(shared_context(
                    &shared.owner,
                    frame.initial_frame.as_ref(),
                    frame.content_sizing,
                    frame.measurement.measurement_size,
                    frame.embedded,
                )?)
            } else {
                None
            };
            if let Some(shared) = frame.shared.as_mut() {
                if shared.active.is_none() {
                    if shared.first_miss.is_none() && shared.edge_index == 0 && !shared.compact {
                        if let Some(cached) = frame_context
                            .as_ref()
                            .and_then(|context| cached_shared_failure(&exhausted_shared, context))
                        {
                            let SharedFailureCacheEntry {
                                failure,
                                parity_mask,
                                ..
                            } = cached;
                            Self::rollback_canvas_measurements(
                                &mut measured_plots,
                                &mut measured_log,
                                frame.entry_measured_mark,
                            );
                            insets.rollback(frame.entry_inset_mark);
                            children.rollback(frame.entry_child_plans_mark);
                            if let Some(measurements) = measurements.as_deref_mut() {
                                measurements.rollback(frame.entry_height_mark);
                            }
                            frame.reset_attempt();
                            pending_failure = Some((failure, parity_mask));
                            continue 'layout;
                        }
                    }
                    let mut exhausted = false;
                    loop {
                        if shared.edge_index >= LEGEND_EDGES.len() {
                            exhausted = true;
                            break;
                        }
                        if shared.compact && !shared.compact_changes {
                            shared.edge_index += 1;
                            shared.compact = false;
                            shared.compact_changes = true;
                            continue;
                        }
                        break;
                    }
                    if exhausted {
                        let final_miss = shared.first_miss.take().unwrap_or_else(|| {
                            FitScope::new(&shared.owner, 0).failure(
                                FitKind::LegendOrGuide,
                                "shared guide cannot fit its containing Canvas frame",
                            )
                        });
                        if !frame.scope.is_root_level() {
                            if let Some(context) = frame_context {
                                Self::reserve_shared_failure_cache(&mut exhausted_shared)?;
                                exhausted_shared.insert(
                                    context.key,
                                    SharedFailureCacheEntry {
                                        failure: final_miss.clone(),
                                        parity_mask: frame.parity_sensitive,
                                        origin_bits: context.origin_bits,
                                    },
                                );
                            }
                        }
                        let parity_mask = frame.parity_sensitive;
                        Self::rollback_canvas_measurements(
                            &mut measured_plots,
                            &mut measured_log,
                            frame.entry_measured_mark,
                        );
                        insets.rollback(frame.entry_inset_mark);
                        children.rollback(frame.entry_child_plans_mark);
                        if let Some(measurements) = measurements.as_deref_mut() {
                            measurements.rollback(frame.entry_height_mark);
                        }
                        frame.reset_attempt();
                        pending_failure = Some((final_miss, parity_mask));
                        continue 'layout;
                    }
                    let edge_index = shared.edge_index;
                    let edge = LEGEND_EDGES[edge_index];
                    let compact = shared.compact;
                    let ordinal = u32::try_from(edge_index * 2 + usize::from(compact))
                        .map_err(|_| Error::Render("Canvas guide ordinal overflowed".into()))?;
                    crate::operation::check()?;
                    round.claim_guide_trial(&shared.owner, 8, ordinal)?;
                    let checkpoint = round.begin_trial()?;
                    round.observe_count(edge as usize)?;
                    round.observe_count(usize::from(compact))?;
                    let height_mark = measurements.as_ref().map_or(0, |value| value.checkpoint());
                    shared.active = Some(ActiveSharedTrial {
                        checkpoint,
                        choice: (edge, compact),
                        marks: SharedTrialMarks {
                            measured: measured_log.len(),
                            insets: insets.mark(),
                            child_plans: children.checkpoint(),
                            height: height_mark,
                        },
                    });
                }
            }
            if !frame.started {
                let mut parity = crate::layout::kernel::OriginParity::default();
                let outcome = {
                    let PendingCanvasLayout {
                        scope,
                        measurement,
                        initial_frame,
                        body_probes,
                        content_sizing,
                        embedded,
                        shared,
                        ..
                    } = &mut frame;
                    let guide_trial = shared
                        .as_ref()
                        .and_then(|value| value.active.as_ref().map(|active| active.choice));
                    let mut no_compact = true;
                    let compact_changes = match shared.as_mut() {
                        Some(value) if value.active.is_some() => &mut value.compact_changes,
                        _ => &mut no_compact,
                    };
                    scope.canvas().build_canvas_attempt_local(
                        *scope,
                        measurement.clone(),
                        initial_frame.as_ref(),
                        body_probes.as_slice(),
                        *content_sizing,
                        round,
                        guide_trial,
                        compact_changes,
                        children,
                        measurements.as_deref_mut(),
                        *embedded,
                        &mut parity,
                    )?
                };
                frame.parity_sensitive |= parity.mask();
                match outcome {
                    FitOutcome::Measured(local) => {
                        let LocalCanvasAttempt {
                            attempt,
                            dimensions,
                            child_owners,
                        } = local;
                        if track_plots {
                            crate::layout::fit::reserve_growth(
                                &mut measured_log,
                                attempt.content.plots.len(),
                                "Canvas measured plot rollback",
                            )?;
                            for panel in &attempt.content.plots {
                                let slot = panel.plot.plot_id.slot;
                                let previous =
                                    measured_plots[slot].replace(Arc::clone(&panel.plot));
                                measured_log.push((slot, previous));
                            }
                        }
                        if !child_owners.is_empty() {
                            let placements = frame.scope.canvas().placements.len();
                            crate::layout::fit::reserve(
                                &mut frame.nested,
                                placements,
                                "Canvas nested plans",
                            )?;
                            frame.nested.resize_with(placements, || None);
                        }
                        frame.attempt = Some(attempt);
                        frame.dimensions = Some(dimensions);
                        frame.child_owners = child_owners;
                        frame.started = true;
                    }
                    FitOutcome::Miss(reason) => {
                        match Self::fail_canvas_attempt_frame(
                            &mut frame,
                            reason,
                            None,
                            round,
                            children,
                            measurements.as_deref_mut(),
                            &mut measured_plots,
                            &mut measured_log,
                            insets,
                        )? {
                            None => Self::push_pending_canvas(&mut stack, frame)?,
                            Some((failure, parity)) => pending_failure = Some((failure, parity)),
                        }
                        continue 'layout;
                    }
                }
            }
            if frame.next_child < frame.child_owners.len() {
                let (index, cell) = frame.child_owners[frame.next_child];
                let child_scope = frame.scope.child_scope(index).ok_or_else(|| {
                    Error::Render("nested Canvas owner has no prepared level".into())
                })?;
                let dimensions = frame
                    .dimensions
                    .ok_or_else(|| Error::Render("Canvas level dimensions missing".into()))?;
                let child_measurement = RootAssignment {
                    candidate: frame.measurement.candidate.clone(),
                    request: frame.measurement.request,
                    measurement_size: frame.measurement.measurement_size,
                };
                let child_canvas = child_scope.canvas();
                let child_frame =
                    Box::new(child_canvas.prepare_canvas_frame_at(child_scope, cell, round)?);
                let child_shared_owner = child_scope
                    .canvas_topology()
                    .shared_guide
                    .as_ref()
                    .map(|slot| slot.owner.clone());
                if let Some(owner) = child_shared_owner.as_ref() {
                    let context = shared_context(
                        owner,
                        child_frame.as_ref(),
                        false,
                        child_measurement.measurement_size,
                        Some(EmbeddedCanvas { dimensions }),
                    )?;
                    if let Some(cached) = cached_shared_failure(&exhausted_shared, &context) {
                        let SharedFailureCacheEntry {
                            failure,
                            parity_mask,
                            ..
                        } = cached;
                        frame.parity_sensitive |= parity_mask;
                        match Self::fail_canvas_attempt_frame(
                            &mut frame,
                            failure,
                            None,
                            round,
                            children,
                            measurements.as_deref_mut(),
                            &mut measured_plots,
                            &mut measured_log,
                            insets,
                        )? {
                            None => Self::push_pending_canvas(&mut stack, frame)?,
                            Some((propagated, parity)) => {
                                pending_failure = Some((propagated, parity));
                            }
                        }
                        continue 'layout;
                    }
                }
                let child_entry_measured_mark = measured_log.len();
                let child_entry_inset_mark = insets.mark();
                let child_entry_child_plans_mark = children.checkpoint();
                let child_entry_height_mark =
                    measurements.as_ref().map_or(0, |value| value.checkpoint());
                let child_body_probes = if child_shared_owner.is_some() {
                    Self::preflight_shared_legend(
                        child_scope,
                        &child_measurement,
                        child_frame.panel_box,
                        children,
                        round,
                    )?
                } else {
                    Vec::new()
                };
                Self::push_pending_canvas(&mut stack, frame)?;
                Self::push_pending_canvas(
                    &mut stack,
                    PendingCanvasLayout::new(
                        child_scope,
                        child_measurement,
                        child_frame.as_ref(),
                        child_body_probes,
                        false,
                        Some(EmbeddedCanvas { dimensions }),
                        child_entry_measured_mark,
                        child_entry_inset_mark,
                        child_entry_child_plans_mark,
                        child_entry_height_mark,
                    ),
                )?;
                continue 'layout;
            }
            let mut attempt = frame
                .attempt
                .take()
                .ok_or_else(|| Error::Render("Canvas level attempt missing".into()))?;
            if !frame.nested.is_empty() {
                attempt.content.nested = std::mem::take(&mut frame.nested);
            }
            let scope_root = frame.scope.root;
            if !scope_root.insets.is_empty() {
                let full_root_size = frame
                    .dimensions
                    .ok_or_else(|| Error::Render("measured Canvas dimensions missing".into()))?
                    .canvas;
                for panel in &attempt.content.plots {
                    crate::operation::check()?;
                    let parent_id = &panel.plot.plot_id;
                    let required = scope_root
                        .inset_roots(parent_id)
                        .iter()
                        .any(|&index| scope_root.inset_level(index).required);
                    if required {
                        insets.measure_parent(scope_root, &panel.plot, full_root_size, round)?;
                    }
                }
            }
            if frame.scope.canvas_topology().cross_level_borrows {
                let all_cells = attempt.content.grid.all_owners()?;
                attempt.content.axes = match frame.scope.canvas().measure_axes(
                    frame.scope,
                    all_cells.as_ref(),
                    |source_slot: usize| {
                        measured_plots
                            .get(source_slot)
                            .and_then(Option::as_deref)
                            .map(|plan| &plan.result)
                            .or_else(|| insets.plot_result(source_slot))
                    },
                    round,
                    frame.content_sizing,
                )? {
                    FitOutcome::Measured(plans) => plans,
                    FitOutcome::Miss(reason) => {
                        match Self::fail_canvas_attempt_frame(
                            &mut frame,
                            reason,
                            None,
                            round,
                            children,
                            measurements.as_deref_mut(),
                            &mut measured_plots,
                            &mut measured_log,
                            insets,
                        )? {
                            None => Self::push_pending_canvas(&mut stack, frame)?,
                            Some((failure, parity)) => pending_failure = Some((failure, parity)),
                        }
                        continue 'layout;
                    }
                };
                if !frame.scope.canvas_topology().plot_grid_lines.is_empty() {
                    let extra_grids = match frame.scope.canvas().measure_plot_grid_lines(
                        frame.scope,
                        |source_slot: usize| {
                            measured_plots
                                .get(source_slot)
                                .and_then(Option::as_deref)
                                .map(|plan| &plan.result)
                                .or_else(|| insets.plot_result(source_slot))
                        },
                    )? {
                        FitOutcome::Measured(plans) => plans,
                        FitOutcome::Miss(reason) => {
                            match Self::fail_canvas_attempt_frame(
                                &mut frame,
                                reason,
                                None,
                                round,
                                children,
                                measurements.as_deref_mut(),
                                &mut measured_plots,
                                &mut measured_log,
                                insets,
                            )? {
                                None => Self::push_pending_canvas(&mut stack, frame)?,
                                Some((failure, parity)) => {
                                    pending_failure = Some((failure, parity));
                                }
                            }
                            continue 'layout;
                        }
                    };
                    for (dest_index, grid) in extra_grids {
                        let pos = attempt
                            .content
                            .plots
                            .binary_search_by_key(&dest_index, |panel| panel.anchor.0)
                            .map_err(|_| {
                                Error::Render(
                                    "Canvas GridLines target Plot missing from measured Canvas content"
                                        .into(),
                                )
                            })?;
                        attempt.content.plots[pos].extra_grid = grid;
                    }
                }
            }
            Self::observe_arranged(&attempt.content, round)?;
            let finished = if let Some(shared) = frame.shared.as_mut() {
                shared.active.take().map(|active| {
                    let ActiveSharedTrial {
                        checkpoint,
                        choice: _,
                        marks,
                    } = active;
                    (marks, round.finish_trial(checkpoint))
                })
            } else {
                None
            };
            if let Some((marks, TrialOutcome::Miss(reason))) = finished {
                match Self::fail_canvas_attempt_frame(
                    &mut frame,
                    reason,
                    Some(marks),
                    round,
                    children,
                    measurements.as_deref_mut(),
                    &mut measured_plots,
                    &mut measured_log,
                    insets,
                )? {
                    None => Self::push_pending_canvas(&mut stack, frame)?,
                    Some((failure, parity)) => pending_failure = Some((failure, parity)),
                }
                continue 'layout;
            }
            if let Some(parent) = stack.last_mut() {
                let (index, cell) = parent.child_owners[parent.next_child];
                parent.nested[index] = Some(NestedCanvasPlan {
                    frame: attempt.frame,
                    outer: cell,
                    root_paint: attempt.root_paint,
                    content: Box::new(attempt.content),
                });
                parent.next_child += 1;
                parent.parity_sensitive |= frame.parity_sensitive;
                continue 'layout;
            }
            break 'layout FitOutcome::Measured(attempt);
        };
        Ok(result)
    }
    #[expect(
        clippy::too_many_lines,
        clippy::too_many_arguments,
        clippy::needless_pass_by_value,
        reason = "one Canvas trial allocates declared tracks and measures every affected child"
    )]
    fn build_canvas_attempt_local(
        &self,
        root: CanvasScope<'_, '_>,
        measurement: RootAssignment,
        initial_frame: &RootFramePlan,
        body_probes: &[Option<Arc<crate::spec::PlotRenderResult>>],
        content_sizing: bool,
        round: &mut crate::layout::kernel::FeedbackRound,
        guide_trial: Option<(crate::guides::LegendPosition, bool)>,
        compact_changes: &mut bool,
        children: &mut crate::decorations::plan::children::ChildPlans,
        mut measurements: Option<&mut sizing::HeightMeasurements>,
        embedded: Option<EmbeddedCanvas>,
        parity: &mut crate::layout::kernel::OriginParity,
    ) -> Result<crate::layout::fit::FitOutcome<LocalCanvasAttempt>, Error> {
        use crate::layout::fit;
        let root_address = root.prefix_address();
        let guide_owner = root_address.child(crate::layout::AddressRole::CanvasSharedLegend, 0)?;
        let scope = FitScope::new(&root_address, round.attempt_ordinal(&guide_owner));
        let guide_scope = FitScope::new(&guide_owner, scope.ordinal);
        let request = &root.request();
        let assigned = measurement.measurement_size;
        let mut canvas_layout = initial_frame.clone();
        let mut full_outer = canvas_layout.panel_box;
        self.coordinate_domains(root, round)?;
        let natural_grid_height = |grid_rect: PixelRect,
                                   top_origin: i64,
                                   shared: bool,
                                   round: &crate::layout::kernel::FeedbackRound,
                                   parity: &mut crate::layout::kernel::OriginParity|
         -> Result<FitOutcome<(f64, bool, Option<f64>)>, Error> {
            // Both height composition and final allocation consume the same
            // root-owned gutters. A probe at a provisional height can choose
            // different ticks and must not replace those scoped inputs locally.
            let gutters = sizing::grid_gutters(root, round)?;
            let grid = tracks::allocate(
                grid_rect,
                top_origin,
                (&self.x_cuts, &self.y_cuts),
                &self.placements,
                root,
                Some(round),
                &self.column_headers,
                &self.row_headers,
                &self.row_titles,
                &gutters,
                request,
                &scope,
                Some(&tracks::ContentSizing {
                    source: self,
                    root,
                    output_dimensions: Some(assigned),
                    initial_sizing: false,
                    round,
                    measurements: measurements.as_deref(),
                    shared_allocation: shared
                        .then(|| GuideAllocation::width(grid_rect.width()))
                        .transpose()?,
                    width: tracks::WidthSizing::Assigned,
                    natural_height: true,
                }),
                parity,
            )?;
            Ok(match grid {
                FitOutcome::Measured(grid) => {
                    FitOutcome::Measured((grid.size.1, grid.y_upper_clamped, grid.y_upper_max))
                }
                FitOutcome::Miss(reason) => FitOutcome::Miss(reason),
            })
        };
        let mut outer = full_outer;
        let mut y_upper_clamped = false;
        let shared_legend = if let Some(slot) = &root.canvas_topology().shared_guide {
            let descriptor = &slot.descriptor;
            let (edge, compact) = guide_trial.expect("shared guide has an owned trial");
            let horizontal = matches!(
                edge,
                crate::guides::LegendPosition::OutsideTop
                    | crate::guides::LegendPosition::OutsideBottom
            );
            let gap = Legend::shared_gap(descriptor, request)?;
            let minimum = match tracks::minimum(
                &self.placements,
                (&self.x_cuts, &self.y_cuts),
                (
                    crate::layout::kernel::nearest_spatial_quanta(full_outer.x0)?,
                    crate::layout::kernel::nearest_spatial_quanta(canvas_layout.insets.top)?,
                ),
                root,
                round,
                request,
                &scope,
                parity,
            )? {
                FitOutcome::Measured(minimum) => minimum,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            let frame = crate::decorations::plan::AssignedGuideFrame::new(edge, minimum, gap);
            let available = frame.available(full_outer, [0.0; 4]);
            let measured = match Legend::measure_assigned(
                Arc::clone(descriptor),
                (available.0, (!content_sizing).then_some(available.1)),
                GuidePlacement::Outside { horizontal },
                compact,
                request,
                compact_changes,
                &guide_scope,
            )? {
                FitOutcome::Measured(legend) => legend,
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            };
            let gap = measured.metrics.shared_gap;
            let frame = crate::decorations::plan::AssignedGuideFrame::new(edge, minimum, gap);
            let (w, h) = (measured.allocation_width(), measured.allocation_height());
            if content_sizing {
                let (grid_rect, top_origin) = match edge {
                    crate::guides::LegendPosition::OutsideLeft => (
                        PixelRect::new(full_outer.x0 + w + gap, full_outer.x1, 0.0, 0.0),
                        canvas_layout.insets.top,
                    ),
                    crate::guides::LegendPosition::OutsideRight => (
                        PixelRect::new(full_outer.x0, full_outer.x1 - (w + gap), 0.0, 0.0),
                        canvas_layout.insets.top,
                    ),
                    crate::guides::LegendPosition::OutsideTop => (
                        PixelRect::new(full_outer.x0, full_outer.x1, 0.0, 0.0),
                        canvas_layout.insets.top + h + gap,
                    ),
                    _ => (
                        PixelRect::new(full_outer.x0, full_outer.x1, 0.0, 0.0),
                        canvas_layout.insets.top,
                    ),
                };
                let (height, clamped, upper_max) = match natural_grid_height(
                    grid_rect,
                    crate::layout::kernel::nearest_spatial_quanta(top_origin)?,
                    true,
                    round,
                    parity,
                )? {
                    FitOutcome::Measured(value) => value,
                    FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
                };
                let (height, upper_height) = if horizontal {
                    (height + h + gap, upper_max.map(|limit| limit + h + gap))
                } else {
                    (height.max(h), upper_max)
                };
                let (frame_plan, frame_clamped) = sizing::content_frame(
                    self,
                    request,
                    assigned.dimensions()?.0,
                    height,
                    upper_height,
                )?;
                y_upper_clamped = clamped || frame_clamped;
                canvas_layout = frame_plan;
                full_outer = canvas_layout.panel_box;
            }
            outer = match frame.assign_fit(full_outer, Some((w, h)), [0.0; 4], &scope)? {
                FitOutcome::Measured(panel) => panel,
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            };
            let placed = frame.place(outer, (w, h));
            let (left, bottom) = (placed.x0, placed.y0);
            Some(crate::decorations::plan::ResolvedLegend {
                bounds: measured.box_at(left, bottom)?,
                legend: measured,
            })
        } else {
            if content_sizing {
                let (height, clamped, upper_max) = match natural_grid_height(
                    PixelRect::new(full_outer.x0, full_outer.x1, 0.0, 0.0),
                    crate::layout::kernel::nearest_spatial_quanta(canvas_layout.insets.top)?,
                    false,
                    round,
                    parity,
                )? {
                    FitOutcome::Measured(value) => value,
                    FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
                };
                let (frame_plan, frame_clamped) = sizing::content_frame(
                    self,
                    request,
                    assigned.dimensions()?.0,
                    height,
                    upper_max,
                )?;
                y_upper_clamped = clamped || frame_clamped;
                canvas_layout = frame_plan;
                full_outer = canvas_layout.panel_box;
                outer = full_outer;
            }
            None
        };
        let shared_allocation = shared_legend
            .as_ref()
            .map(|_| GuideAllocation::bounds(outer))
            .transpose()?;
        let shared_width = shared_legend
            .as_ref()
            .map(|_| GuideAllocation::width(outer.width()))
            .transpose()?;
        let canvas_size = if embedded.is_some() {
            None
        } else {
            Some(assigned.finish_height(
                canvas_layout.panel_box.y1 + canvas_layout.insets.top,
                content_sizing,
            )?)
        };
        let dimensions = embedded.map_or_else(
            || PlotMeasureDimensions {
                canvas: canvas_size.expect("top-level Canvas dimensions"),
                output_override: Some(assigned),
            },
            |value| value.dimensions,
        );
        let root_height_q = crate::layout::kernel::nearest_spatial_quanta(
            dimensions.canvas.layout_dimensions()?.1,
        )?;
        let top_origin = i64::try_from(
            i128::from(root_height_q)
                - i128::from(crate::layout::kernel::nearest_spatial_quanta(outer.y1)?),
        )
        .map_err(|_| Error::Render("Canvas grid top origin overflowed layout quanta".into()))?;
        let grid_address = root.grid_address()?;
        let grid_len = self.placements.grid_len();
        let mut requirements = Vec::new();
        if self.placements.is_grid() {
            let provisional = match tracks::allocate(
                outer,
                top_origin,
                (&self.x_cuts, &self.y_cuts),
                &self.placements,
                root,
                Some(round),
                &self.column_headers,
                &self.row_headers,
                &self.row_titles,
                &[],
                request,
                &scope.child(crate::layout::AddressRole::CanvasGrid, 0)?,
                content_sizing
                    .then_some(tracks::ContentSizing {
                        source: self,
                        root,
                        output_dimensions: dimensions.output_override,
                        initial_sizing: false,
                        round,
                        measurements: measurements.as_deref(),
                        shared_allocation: shared_width,
                        width: tracks::WidthSizing::Assigned,
                        natural_height: false,
                    })
                    .as_ref(),
                parity,
            )? {
                FitOutcome::Measured(grid) => grid,
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            };
            let provisional_all = provisional.all_owners()?;
            if self.category_labels == CanvasCategoryLabels::FirstColumnPerRow {
                let _ = self.category_bands()?;
                for band in &root.canvas_topology().category_bands {
                    let first = root.plot(&band[0])?;
                    let first_index = first.scope.canvas_slot.expect("Canvas slot");
                    let row = first_index / self.columns;
                    let dependencies = root.consumed_guide_dependencies(
                        first_index,
                        provisional_all[first_index]
                            .expect("configured owner assignment")
                            .width(),
                        shared_allocation,
                        round,
                    )?;
                    let guides = GuideConsumption {
                        use_kind: root.canvas_guide_use(first_index, first),
                        dependencies: &dependencies,
                        ..SUPPRESSED_GUIDES
                    };
                    let expected = category_probe(
                        root,
                        &measurement,
                        dimensions,
                        provisional_all[first_index].expect("configured owner assignment"),
                        guides,
                        children,
                        first_index,
                        round,
                    )?;
                    let expected_selection = first.source.y_axis_spec().category_labels.clone();
                    for id in &band[1..] {
                        let registered = root.plot(id)?;
                        let index = registered.scope.canvas_slot.expect("Canvas slot");
                        if expected_selection != registered.source.y_axis_spec().category_labels {
                            return Err(Error::Data(
                                "shared category axes require identical label selection policies"
                                    .into(),
                            ));
                        }
                        let dependencies = root.consumed_guide_dependencies(
                            index,
                            provisional_all[index]
                                .expect("configured owner assignment")
                                .width(),
                            shared_allocation,
                            round,
                        )?;
                        let guides = GuideConsumption {
                            use_kind: root.canvas_guide_use(index, registered),
                            dependencies: &dependencies,
                            ..SUPPRESSED_GUIDES
                        };
                        if category_probe(
                            root,
                            &measurement,
                            dimensions,
                            provisional_all[index].expect("configured owner assignment"),
                            guides,
                            children,
                            index,
                            round,
                        )? != expected
                        {
                            return Err(Error::Data(
                                format!("canvas row {row} category domains differ across panels")
                                    .into(),
                            ));
                        }
                    }
                }
            }
            round.begin_owner(&grid_address)?;
            round.observe_box(outer)?;
            fit::reserve(&mut requirements, grid_len, "Canvas gutter requirements")?;
            for index in 0..grid_len {
                let address = grid_address.child(
                    crate::layout::AddressRole::CanvasCell,
                    u32::try_from(index)
                        .map_err(|_| Error::Render("canvas grid address overflowed".into()))?,
                )?;
                let [left, right, bottom, top] = round.assigned_axis_gutters(&address);
                let owned = round.insets(&address, FeedbackKind::OwnedInk);
                let top = top + owned[3];
                requirements.push((
                    index / self.columns,
                    index % self.columns,
                    EdgeSpaceRequirements {
                        left,
                        right,
                        bottom,
                        top,
                    },
                ));
            }
            for (group_index, group) in root.canvas_topology().range_groups.iter().enumerate() {
                let address = grid_address.child(
                    crate::layout::AddressRole::CanvasRangeGroup,
                    u32::try_from(group_index)
                        .map_err(|_| Error::Render("canvas group address overflowed".into()))?,
                )?;
                let alignment = round.insets(&address, FeedbackKind::SharedAlignment);
                for id in group {
                    let Some(index) = root.plots[id.slot]
                        .scope
                        .canvas_slot
                        .filter(|&slot| slot < grid_len)
                    else {
                        continue;
                    };
                    requirements[index].2.left = requirements[index].2.left.max(alignment[0]);
                    requirements[index].2.right = requirements[index].2.right.max(alignment[1]);
                }
            }
            if !content_sizing {
                if let FitOutcome::Miss(failure) = self.complete_cell_gutters(
                    root,
                    &measurement,
                    dimensions,
                    &provisional_all,
                    request,
                    children,
                    round,
                    &mut requirements,
                    shared_allocation,
                )? {
                    return Ok(FitOutcome::Miss(failure));
                }
            }
        } else {
            let body_address = root_address.child(crate::layout::AddressRole::CanvasBody, 0)?;
            round.begin_owner(&body_address)?;
            round.observe_box(outer)?;
        }
        let alloc_scope = if self.placements.is_grid() {
            scope.child(crate::layout::AddressRole::CanvasGrid, 0)?
        } else {
            scope.clone()
        };
        let grid = match tracks::allocate(
            outer,
            top_origin,
            (&self.x_cuts, &self.y_cuts),
            &self.placements,
            root,
            Some(round),
            &self.column_headers,
            &self.row_headers,
            &self.row_titles,
            &requirements,
            request,
            &alloc_scope,
            content_sizing
                .then_some(tracks::ContentSizing {
                    source: self,
                    root,
                    output_dimensions: dimensions.output_override,
                    initial_sizing: false,
                    round,
                    measurements: measurements.as_deref(),
                    shared_allocation: shared_width,
                    width: tracks::WidthSizing::Assigned,
                    natural_height: false,
                })
                .as_ref(),
            parity,
        )? {
            FitOutcome::Measured(grid) => grid,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        grid.observe(round)?;
        let all_cells = grid.all_owners()?;
        let cells = all_cells.as_ref();
        let content_insets = &grid.content_insets;
        let headers = &grid.headers;
        let row_titles = &grid.row_titles;
        let mut measured = Vec::new();
        let mut grid_requirements = Vec::new();
        fit::reserve(
            &mut measured,
            self.placements.len(),
            "Canvas measured children",
        )?;
        fit::reserve(
            &mut grid_requirements,
            grid_len,
            "Canvas measured requirements",
        )?;
        let mut child_miss = None;
        Self::update_shared_tick_spans(root, &measurement, cells, round)?;
        for GridSlot(index) in &root.canvas_topology().producers {
            let index = *index;
            let Some(registered) = root.canvas_plot(index) else {
                continue;
            };
            let plot = registered.source;
            let intrinsic = root.plot_intrinsic(&registered.scope.id)?;
            let is_free = self.placements.free_order(index);
            let kind = plot.kind();
            let theme = &crate::text::TextRequestContext::new(&registered.appearance, request.text);
            let child_scope = FitScope::new(&registered.scope.address, scope.ordinal);
            let cell = cells[index].expect("configured owner assignment");
            if let Some(order) = is_free {
                for word in self.placements.free_owners()[order].rect.bits() {
                    round.observe_count(usize::try_from(word & 0xffff_ffff).unwrap_or(0))?;
                    round.observe_count(usize::try_from(word >> 32).unwrap_or(0))?;
                }
            } else {
                for value in self.owner_topology(index).expect("Plot topology") {
                    round.observe_count(value)?;
                }
            }
            let local = match plot_text::PlotLocalTextPlan::measure(
                registered,
                intrinsic,
                &root.operation,
                cell,
                theme,
                [self.panel_title_alignment, self.panel_subtitle_alignment],
                root.canvas_prose(&registered.scope.id),
                &child_scope,
                sizing::axis_inputs(root, registered, round, false)?.0,
            )? {
                FitOutcome::Measured(local) => local,
                FitOutcome::Miss(reason) => {
                    FitFailure::retain_least(&mut child_miss, reason);
                    continue;
                }
            };
            let owner = &registered.scope.address;
            let row_flexible = if let Some(order) = is_free {
                !y_upper_clamped
                    && !grid.free_y_upper_clamped()
                    && self.placements.free_owners()[order].rect.is_fraction()
            } else {
                let footprint = self.placements.footprint(index).expect("Plot owner");
                !y_upper_clamped
                    && crate::layout::kernel::cut_span_positive_slope(
                        &self.y_cuts,
                        footprint.row,
                        footprint.row_span,
                    )
            };
            let fill_content_height = content_sizing
                && row_flexible
                && self.legend_policy == CanvasLegendPolicy::PerPlot
                && !matches!(kind, PlotKind::Heatmap | PlotKind::Beeswarm);
            let factory = root.plot_assignment_factory(&measurement, &registered.scope.id)?;
            let mut allocation = probe_allocation(dimensions, local.body, round, owner);
            allocation.content_height = fill_content_height;
            allocation.fill_content_height = fill_content_height;
            allocation.guide.edge = plot.legend_position_spec();
            let entry = factory.assign(allocation, round, None)?;
            if shared_legend.is_some() {
                let base = body_probes[index]
                    .as_ref()
                    .expect("shared guide body probe");
                if let FitOutcome::Miss(reason) = crate::decorations::plan::check_assigned_body(
                    &factory.context(&entry, SUPPRESSED_GUIDES, &child_scope)?,
                    base,
                    full_outer,
                    local.body,
                    theme,
                    &child_scope,
                )? {
                    FitFailure::retain_least(&mut child_miss, reason);
                }
            }
            plot.configured_source_rows()?;
            let dependencies =
                root.consumed_guide_dependencies(index, cell.width(), shared_allocation, round)?;
            let use_kind = root.canvas_guide_use(index, registered);
            let role = if use_kind == GuideUse::Local {
                crate::decorations::plan::LegendRole::Panel
            } else {
                crate::decorations::plan::LegendRole::Suppressed
            };
            let guide = if role == crate::decorations::plan::LegendRole::Panel {
                registered.local_guide_slot()?
            } else {
                None
            };
            let guides = GuideConsumption {
                dependencies: &dependencies,
                use_kind,
                local_guide: guide.as_ref(),
            };
            let panel_plan =
                match children.plan(&factory, entry, role, guides, &child_scope, round, owner)? {
                    FitOutcome::Measured(result) => result,
                    FitOutcome::Miss(failure) => {
                        FitFailure::retain_least(&mut child_miss, failure);
                        continue;
                    }
                };
            if fill_content_height {
                let (target, parent_insets) = if is_free.is_some() {
                    (owner.clone(), [0; 4])
                } else {
                    (
                        grid_address.child(
                            crate::layout::AddressRole::CanvasCell,
                            u32::try_from(index).map_err(|_| {
                                Error::Render("Canvas content height address overflowed".into())
                            })?,
                        )?,
                        content_insets[index],
                    )
                };
                let preferred = sizing::measured_preference(
                    registered,
                    intrinsic,
                    &root.operation,
                    &panel_plan,
                    cell.height() - local.body.height(),
                    round,
                    owner,
                    theme,
                    sizing::axis_inputs(root, registered, round, false)?.0,
                )?;
                if let Some(measurements) = measurements.as_deref_mut() {
                    let (ranges, provenance, resolved_x) =
                        sizing::axis_inputs(root, registered, round, false)?;
                    measurements.record(
                        registered,
                        Some(self),
                        dimensions.output_override,
                        ranges,
                        provenance,
                        resolved_x,
                        cell.width(),
                        preferred,
                        parent_insets,
                        round,
                        &target,
                        guides,
                    )?;
                }
                let request = round.request_insets(
                    owner,
                    &target,
                    FeedbackKind::ContentHeight,
                    [cell.width(), 0.0, preferred, 0.0],
                )?;
                if request.is_some() || preferred > cell.height() + 1.0 / 1024.0 {
                    round.miss(
                        &target,
                        crate::layout::kernel::FitKind::TrackOrResidual,
                        &[request],
                        "selected Plot guide and prose require their measured content row",
                    )?;
                }
            }
            #[cfg(test)]
            CANVAS_ASSIGNED_PANEL_EVIDENCE.with(|evidence| {
                assert_eq!(panel_plan.selected.cell, local.body);
                evidence
                    .borrow_mut()
                    .push((local.body, panel_plan.result.layout.projection.panel_box()));
            });
            let measured_pos = measured.len();
            if is_free.is_none() {
                let row = index / self.columns;
                let column = index % self.columns;
                let requirement = if let Some(axes) = panel_plan.result.axes.as_ref() {
                    match fit::outcome(EdgeSpaceRequirements::measure_header(axes, theme))? {
                        FitOutcome::Measured(requirement) => requirement,
                        FitOutcome::Miss(failure) => {
                            FitFailure::retain_least(&mut child_miss, failure);
                            continue;
                        }
                    }
                } else if panel_plan.result.decoration_mode
                    == crate::spec::DecorationMode::SelfManaged
                {
                    EdgeSpaceRequirements::default()
                } else {
                    return Err(Error::Render(
                        "composed panel is missing its measured axes".into(),
                    ));
                };
                grid_requirements.push((row, column, requirement, measured_pos));
            }
            measured.push((index, panel_plan, local));
        }
        if let Some(failure) = child_miss {
            return Ok(FitOutcome::Miss(failure));
        }
        if self.placements.is_grid() {
            for (group_index, group) in root.canvas_topology().range_groups.iter().enumerate() {
                let address = grid_address.child(
                    crate::layout::AddressRole::CanvasRangeGroup,
                    u32::try_from(group_index)
                        .map_err(|_| Error::Render("canvas group address overflowed".into()))?,
                )?;
                let mut alignment = [0.0_f64; 4];
                let mut any_grid_member = false;
                for id in group {
                    let Some(index) = root.plots[id.slot]
                        .scope
                        .canvas_slot
                        .filter(|&slot| slot < grid_len)
                    else {
                        continue;
                    };
                    if let Some((_, _, requirement, _)) = grid_requirements
                        .iter()
                        .find(|(row, column, _, _)| row * self.columns + column == index)
                    {
                        any_grid_member = true;
                        alignment[0] = alignment[0].max(requirement.left);
                        alignment[1] = alignment[1].max(requirement.right);
                    }
                }
                if any_grid_member {
                    if let Some(request) = round.request_insets(
                        &address,
                        &address,
                        FeedbackKind::SharedAlignment,
                        alignment,
                    )? {
                        round.miss(
                            &address,
                            FitKind::TrackOrResidual,
                            &[Some(request)],
                            "shared range group requires aligned panel edges",
                        )?;
                    }
                }
            }
            for (row, column, requirement, measured_pos) in grid_requirements {
                let index = row * self.columns + column;
                let plan = &measured[measured_pos].1;
                let address = grid_address.child(
                    crate::layout::AddressRole::CanvasCell,
                    u32::try_from(index)
                        .map_err(|_| Error::Render("canvas grid address overflowed".into()))?,
                )?;
                round.observe_box(cells[index].expect("measured owner assignment"))?;
                if let Some(request) = round.request_panel_gutters(
                    &address,
                    [
                        requirement.left,
                        requirement.right,
                        requirement.bottom,
                        requirement.top,
                    ],
                    content_sizing,
                    plan.result.axes.as_ref(),
                )? {
                    round.miss(
                        &address,
                        crate::layout::kernel::FitKind::Tick,
                        &[Some(request)],
                        "canvas cell requires measured decoration gutters",
                    )?;
                }
            }
        }

        if root
            .canvas_topology()
            .alignment_groups
            .iter()
            .any(|groups| !groups.is_empty())
        {
            let mut plans: Vec<Option<&crate::decorations::plan::MeasuredPlotPlan>> = Vec::new();
            fit::reserve(
                &mut plans,
                self.placements.len(),
                "Canvas alignment measured plans",
            )?;
            plans.resize(self.placements.len(), None);
            for (position, (index, plan, _)) in measured.iter().enumerate() {
                if position % 128 == 0 {
                    crate::operation::check()?;
                }
                if *index < plans.len() {
                    plans[*index] = Some(plan.as_ref());
                }
            }
            self.apply_alignment_feedback(root, &plans, round)?;
        }

        debug_assert!(measured
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0 && pair[0].1.plot_id.slot < pair[1].1.plot_id.slot));
        let (axes, extra_grids) = if root.canvas_topology().cross_level_borrows {
            (Vec::new(), Vec::new())
        } else {
            let lookup = |source_slot: usize| {
                measured
                    .binary_search_by_key(&source_slot, |(_, plan, _)| plan.plot_id.slot)
                    .ok()
                    .map(|pos| &measured[pos].1.result)
            };
            let axes = match self.measure_axes(root, cells, lookup, round, content_sizing)? {
                FitOutcome::Measured(plans) => plans,
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            };
            let extra_grids = if root.canvas_topology().plot_grid_lines.is_empty() {
                Vec::new()
            } else {
                match self.measure_plot_grid_lines(root, lookup)? {
                    FitOutcome::Measured(plans) => plans,
                    FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
                }
            };
            (axes, extra_grids)
        };
        let mut guide_panels = Vec::new();
        for (index, cell) in cells.iter().enumerate() {
            let Some((panel, theme)) = root.guide_panel(index) else {
                continue;
            };
            let cell = cell.expect("guide panel allocation");
            fit::reserve(&mut guide_panels, 1, "Canvas guide panels")?;
            match panel.select(root.level_id(), index, cell, &theme, round)? {
                FitOutcome::Measured(plan) => guide_panels.push(plan),
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            }
        }

        let mut text_panels = Vec::new();
        crate::render::backend::reserve_text_records(
            &mut text_panels,
            self.placements.texts().flatten().count(),
        )?;
        for (index, text_panel) in self.placements.texts().enumerate() {
            let Some(text_panel) = text_panel else {
                continue;
            };
            let Some(PanelIntrinsics::Text(intrinsic)) = root.canvas_panels()[index].as_ref()
            else {
                unreachable!("configured TextPanel retains prepared intrinsics");
            };
            match fit::outcome(TextPanelPlan::measure(
                text_panel.as_ref(),
                index,
                cells[index].expect("configured TextPanel assignment"),
                request,
                *intrinsic,
                &scope,
            ))? {
                FitOutcome::Measured(mut plan) => {
                    if !root.is_root_level() {
                        plan.layer = String::new();
                        crate::data::source::reserve_source_string(&mut plan.layer, 48)?;
                        write!(plan.layer, "canvas-{}-text-panel-{index}", root.level_id())
                            .expect("admitted nested Canvas layer name");
                    }
                    text_panels.push(plan);
                }
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            }
        }

        for text_panel in &text_panels {
            let source = self
                .placements
                .text(text_panel.anchor)
                .expect("measured TextPanel");
            if let Some(title) = &source.title {
                round.observe_authored_text(title)?;
            }
            round.observe_authored_text(&source.body)?;
            round.observe_box(text_panel.cell)?;
            if let Some((title, _)) = &text_panel.title {
                round.observe_text_block(title)?;
            }
            round.observe_text_block(&text_panel.body.0)?;
        }
        for header in headers.iter().chain(row_titles) {
            round.observe_authored_text(&header.request)?;
            round.observe_text(&header.text.plan)?;
            round.observe_number(header.text.placement.position.x)?;
            round.observe_number(header.text.placement.position.y)?;
        }
        round.observe_count(usize::from(shared_legend.is_some()))?;
        if let Some(legend) = &shared_legend {
            legend.observe_feedback(round, legend.legend.available_width())?;
        }

        let mut panels = Vec::new();
        fit::reserve(&mut panels, measured.len(), "Canvas selected panels")?;
        let mut extra_grids = extra_grids.into_iter().peekable();
        for (index, panel_plan, local) in measured {
            let _ = cells[index].expect("measured owner assignment");
            let mut layers = [String::new(), String::new()];
            for (layer, suffix) in layers.iter_mut().zip(["legend", "title"]) {
                crate::data::source::reserve_source_string(layer, 48)?;
                if root.is_root_level() {
                    write!(layer, "panel-{index}-{suffix}").expect("admitted Canvas layer name");
                } else {
                    write!(layer, "canvas-{}-panel-{index}-{suffix}", root.level_id())
                        .expect("admitted Canvas layer name");
                }
            }
            let [legend, header_layer] = layers;
            let legend = panel_plan
                .legend
                .as_ref()
                .map(|guide| guide.legend.select(guide.bounds))
                .transpose()?
                .map(|draw| (legend, draw));
            let extra_grid = if extra_grids
                .peek()
                .is_some_and(|(dest_index, _)| *dest_index == index)
            {
                extra_grids.next().and_then(|(_, grid)| grid)
            } else {
                None
            };
            panels.push(OwnedCanvasPlot {
                anchor: crate::orchestrator::root::GridSlot(index),
                plot: panel_plan,
                extra_grid,
                prose: local.text,
                prose_layer: header_layer,
                legend,
            });
        }
        let (width, height) = dimensions.canvas_size().layout_dimensions()?;
        let element_count = self.placements.elements().flatten().count();
        let mut element_panels = Vec::new();
        fit::reserve(&mut element_panels, element_count, "Canvas element panels")?;
        for (index, element) in self.placements.elements().enumerate() {
            let Some(element) = element else {
                continue;
            };
            let Some(PanelIntrinsics::Element(intrinsic)) = root.canvas_panels()[index].as_ref()
            else {
                unreachable!("configured Element panel retains prepared intrinsics");
            };
            let cell = cells[index].expect("element panel allocation");
            let placement_id = self
                .placements
                .owner_identity(index)
                .expect("element owner identity");
            let panel_path = root.owner_path(index);
            let owner_address = root.owner_container_address(index)?;
            match element_panel::ElementPanelPlan::select(
                index,
                element,
                intrinsic,
                cell,
                (width, height),
                root.canvas_root_id(),
                root.ancestors(),
                placement_id,
                &panel_path,
                request,
                root.operation(),
                &scope,
                &owner_address,
                round,
                self.root_size.automatic_height(),
            )? {
                FitOutcome::Measured(mut plan) => {
                    if !root.is_root_level() {
                        plan.layer = String::new();
                        crate::data::source::reserve_source_string(&mut plan.layer, 48)?;
                        write!(
                            plan.layer,
                            "canvas-{}-panel-{index}-element",
                            root.level_id()
                        )
                        .expect("admitted nested Canvas element layer");
                    }
                    element_panels.push(plan);
                }
                FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
            }
        }
        let fixed_panels = crate::data::source::collect_source(
            (0..self.placements.len())
                .filter_map(|index| self.placements.fixed(index).map(|panel| (index, panel)))
                .map(|(index, panel)| {
                    let cell = cells[index].expect("fixed panel allocation");
                    let allocation = crate::layout::Rect::from_panel(cell, height)?;
                    Ok((index, panel.place(allocation)?))
                }),
        )?;
        let mut child_owners = Vec::new();
        if root.has_children() {
            fit::reserve(
                &mut child_owners,
                self.placements.len(),
                "Canvas nested owner boxes",
            )?;
            for (index, cell) in cells.iter().enumerate().take(self.placements.len()) {
                if root.child_level(index).is_some() {
                    child_owners.push((index, cell.expect("nested Canvas owner allocation")));
                }
            }
        }
        drop(all_cells);
        let content = OwnedCanvasPlan {
            level_id: root.level_id(),
            grid,
            axes,
            plots: panels,
            text_panels,
            guide_panels,
            element_panels,
            fixed_panels,
            shared_guide: shared_legend
                .as_ref()
                .map(|legend| legend.legend.select(legend.bounds))
                .transpose()?,
            shared_guide_placement: shared_legend
                .as_ref()
                .map(|legend| legend.legend.placement()),
            nested: Vec::new(),
        };
        Ok(FitOutcome::Measured(LocalCanvasAttempt {
            attempt: CanvasAttempt {
                frame: Box::new(canvas_layout),
                content,
                root_paint: request.surfaces.canvas_root,
                size: canvas_size,
            },
            dimensions,
            child_owners,
        }))
    }

    fn observe_arranged(
        content: &OwnedCanvasPlan,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> Result<(), Error> {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        for panel in &content.text_panels {
            for (block, placement) in panel.title.iter().chain([&panel.body]) {
                geometry.text(*placement, block.plan(), None)?;
            }
        }
        for header in content.grid.row_titles.iter().chain(&content.grid.headers) {
            geometry.text(header.text.placement, &header.text.plan, None)?;
        }
        for panel in &content.guide_panels {
            panel.draw.geometry(&mut geometry)?;
        }
        for panel in &content.element_panels {
            panel.observe_geometry(&mut geometry)?;
        }
        if let Some(legend) = &content.shared_guide {
            legend.geometry(&mut geometry)?;
        }
        geometry.observe_feedback(round)?;
        for panel in &content.plots {
            round.observe_box(
                content
                    .grid
                    .owner_rect(panel.anchor.0)
                    .expect("measured owner assignment"),
            )?;
            round.observe_box(panel.plot.selected.cell)?;
            panel.prose.observe(round)?;

            let mut geometry = crate::render::geometry::GeometrySnapshot::new();
            panel.prose.geometry(&mut geometry)?;
            if let Some((_, legend)) = &panel.legend {
                legend.geometry(&mut geometry)?;
            }
            geometry.observe_feedback(round)?;
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "render consumes the frozen plan, scoped placement base and picking collector"
    )]
    pub(crate) fn render_planned_canvas(
        &self,
        prepared_root: &Root<'_>,
        plan: &MeasuredOwnedPlan,
        width: f64,
        height: f64,
        placement_context: &CapturedSlotPlacementContext<'_>,
        backend: &mut dyn Backend,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> Result<(), Error> {
        use crate::decorations::apply;
        let scope = CanvasScope::root(prepared_root);
        let root_path = PanelPath::root();
        apply::root_surface(
            backend,
            PixelRect::new(0.0, width, 0.0, height),
            plan.root_paint,
        )?;
        let MeasuredRootContent::Canvas(content) = &plan.content else {
            unreachable!("measured Canvas content")
        };
        self.render_canvas_body(
            scope,
            content,
            prepared_root,
            plan,
            placement_context,
            backend,
            picking,
        )?;
        if let Some(legend) = &content.shared_guide {
            with_paint(
                backend,
                &root_path,
                PaintRole::SharedLegend,
                None,
                |backend| {
                    with_layer(backend, "canvas-shared-legend", |backend| {
                        legend.draw(backend)
                    })
                },
            )?;
        }
        with_paint(backend, &root_path, PaintRole::RootProse, None, |backend| {
            plan.frame.root_text.draw_retained(backend)
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "nested rendering carries the frozen plan, slot placement context, clip and picker"
    )]
    fn render_nested_canvas(
        &self,
        scope: CanvasScope<'_, '_>,
        nested: &NestedCanvasPlan,
        root: &Root<'_>,
        measured: &MeasuredOwnedPlan,
        placement_context: &CapturedSlotPlacementContext<'_>,
        backend: &mut dyn Backend,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> Result<(), Error> {
        let mut clipped = FreePanelBackend::new(backend, nested.outer);
        let owner = scope.prefix_path();
        with_paint(
            &mut clipped,
            &owner,
            PaintRole::PanelSurface,
            None,
            |backend| {
                backend.draw_surface(
                    nested.outer,
                    nested.root_paint,
                    crate::render::backend::SurfaceRole::InlinePanel,
                )
            },
        )?;
        self.render_canvas_body(
            scope,
            &nested.content,
            root,
            measured,
            placement_context,
            &mut clipped,
            picking,
        )?;
        if let Some(legend) = &nested.content.shared_guide {
            let layer = format!("canvas-{}-shared-legend", scope.level_id());
            with_paint(
                &mut clipped,
                &owner,
                PaintRole::SharedLegend,
                None,
                |backend| with_layer(backend, &layer, |backend| legend.draw(backend)),
            )?;
        }
        with_paint(
            &mut clipped,
            &owner,
            PaintRole::RootProse,
            None,
            |backend| nested.frame.root_text.draw_retained(backend),
        )?;
        if !self.slot_placements.is_empty() {
            crate::operation::phase(crate::errors::OperationPhase::Prepare)?;
            let placements = self.prepare_captured_slot_placements(scope, placement_context)?;
            crate::operation::phase(crate::errors::OperationPhase::Freeze)?;
            for placement in placements {
                with_paint(
                    &mut clipped,
                    &placement.owner,
                    placement.role,
                    None,
                    |backend| backend.draw_fixed_content(&placement.content),
                )?;
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "preserves exact grid z-order and paints free panels in current order with clipping"
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "Canvas paint preserves frozen plans, slot placement context, clip and picking"
    )]
    fn render_canvas_body(
        &self,
        scope: CanvasScope<'_, '_>,
        content: &OwnedCanvasPlan,
        prepared_root: &Root<'_>,
        measured: &MeasuredOwnedPlan,
        placement_context: &CapturedSlotPlacementContext<'_>,
        backend: &mut dyn Backend,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> Result<(), Error> {
        use crate::decorations::apply;
        let root = scope.prefix_path();
        let grid_len = self.placements.grid_len();
        if self.placements.is_grid() {
            for panel in content
                .plots
                .iter()
                .filter(|panel| panel.anchor.0 < grid_len)
            {
                apply::panel_surface(&panel.plot, backend)?;
            }
            for panel in content
                .plots
                .iter()
                .filter(|panel| panel.anchor.0 < grid_len)
            {
                apply::apply_grid_with_extra(
                    &panel.plot.layers.as_ref().expect("Canvas plot layers").grid,
                    &panel.plot,
                    panel.extra_grid.as_ref(),
                    backend,
                )?;
            }
            for panel in content
                .plots
                .iter()
                .filter(|panel| panel.anchor.0 < grid_len)
            {
                self.render_plot_content(panel, prepared_root, measured, backend, picking)?;
            }
            for panel in content.axes.iter().filter(|panel| panel.anchor < grid_len) {
                if let Some(plan) = &panel.plan {
                    let owner = scope.owner_path(panel.anchor);
                    with_paint(backend, &owner, PaintRole::Axes, None, |backend| {
                        plan.draw_panel(backend, &owner, picking)
                    })?;
                }
            }
            for panel in content
                .text_panels
                .iter()
                .filter(|panel| panel.anchor < grid_len)
            {
                let owner = scope.owner_path(panel.anchor);
                with_paint(backend, &owner, PaintRole::TextPanel, None, |backend| {
                    draw_text_panel(panel, backend)
                })?;
            }
            for panel in content
                .guide_panels
                .iter()
                .filter(|panel| panel.anchor < grid_len)
            {
                let owner = scope.owner_path(panel.anchor);
                panel.paint(backend, &owner, picking)?;
            }
            for panel in content
                .element_panels
                .iter()
                .filter(|panel| panel.anchor < grid_len)
            {
                let owner = scope.owner_path(panel.anchor);
                panel.paint(backend, &owner)?;
            }
            for (index, panel) in content
                .fixed_panels
                .iter()
                .filter(|(index, _)| *index < grid_len)
            {
                let owner = scope.owner_path(*index);
                let role = if panel.is_frozen() {
                    PaintRole::FrozenPanel
                } else {
                    PaintRole::ImagePanel
                };
                with_paint(backend, &owner, role, None, |backend| {
                    backend.draw_fixed_content(panel)
                })?;
            }
            for index in 0..grid_len {
                if let Some(nested) = content.nested.get(index).and_then(Option::as_ref) {
                    let child_scope = scope.child_scope(index).ok_or_else(|| {
                        Error::Render("nested Canvas render owner has no prepared level".into())
                    })?;
                    child_scope.canvas().render_nested_canvas(
                        child_scope,
                        nested,
                        prepared_root,
                        measured,
                        placement_context,
                        backend,
                        picking,
                    )?;
                }
            }
            if !content.grid.row_titles.is_empty() {
                let mut layer = String::new();
                let name = if scope.is_root_level() {
                    "canvas-row-titles"
                } else {
                    crate::data::source::reserve_source_string(&mut layer, 48)?;
                    write!(layer, "canvas-{}-row-titles", scope.level_id())
                        .expect("admitted nested Canvas row-titles layer");
                    layer.as_str()
                };
                with_paint(backend, &root, PaintRole::RowTitles, None, |backend| {
                    draw_canvas_headers(name, &content.grid.row_titles, backend)
                })?;
            }
            if !content.grid.headers.is_empty() {
                let mut layer = String::new();
                let name = if scope.is_root_level() {
                    "canvas-shared-headers"
                } else {
                    crate::data::source::reserve_source_string(&mut layer, 48)?;
                    write!(layer, "canvas-{}-shared-headers", scope.level_id())
                        .expect("admitted nested Canvas headers layer");
                    layer.as_str()
                };
                with_paint(backend, &root, PaintRole::Headers, None, |backend| {
                    draw_canvas_headers(name, &content.grid.headers, backend)
                })?;
            }
        }
        if self.placements.has_free_panels() {
            let mut free_plots = content
                .plots
                .iter()
                .filter(|panel| panel.anchor.0 >= grid_len)
                .peekable();
            let mut free_axes = content
                .axes
                .iter()
                .filter(|panel| panel.anchor >= grid_len)
                .peekable();
            let mut free_texts = content
                .text_panels
                .iter()
                .filter(|panel| panel.anchor >= grid_len)
                .peekable();
            let mut free_guides = content
                .guide_panels
                .iter()
                .filter(|panel| panel.anchor >= grid_len)
                .peekable();
            let mut free_elements = content
                .element_panels
                .iter()
                .filter(|panel| panel.anchor >= grid_len)
                .peekable();
            let mut free_fixed = content
                .fixed_panels
                .iter()
                .filter(|(index, _)| *index >= grid_len)
                .peekable();
            for order in 0..self.placements.free_count() {
                let index = grid_len + order;
                let owner = scope.owner_path(index);
                let free_box = content.grid.free_owners()[order];
                let mut clipped = FreePanelBackend::new(backend, free_box);
                if let Some(nested) = content.nested.get(index).and_then(Option::as_ref) {
                    let child_scope = scope.child_scope(index).ok_or_else(|| {
                        Error::Render("nested Canvas render owner has no prepared level".into())
                    })?;
                    child_scope.canvas().render_nested_canvas(
                        child_scope,
                        nested,
                        prepared_root,
                        measured,
                        placement_context,
                        &mut clipped,
                        picking,
                    )?;
                } else if let Some(panel) = free_plots.next_if(|panel| panel.anchor.0 == index) {
                    apply::panel_surface(&panel.plot, &mut clipped)?;
                    apply::apply_grid_with_extra(
                        &panel.plot.layers.as_ref().expect("Canvas plot layers").grid,
                        &panel.plot,
                        panel.extra_grid.as_ref(),
                        &mut clipped,
                    )?;
                    self.render_plot_content(
                        panel,
                        prepared_root,
                        measured,
                        &mut clipped,
                        picking,
                    )?;
                } else if let Some(panel) = free_axes.next_if(|panel| panel.anchor == index) {
                    if let Some(plan) = &panel.plan {
                        with_paint(&mut clipped, &owner, PaintRole::Axes, None, |backend| {
                            plan.draw_panel(backend, &owner, picking)
                        })?;
                    }
                } else if let Some(panel) = free_texts.next_if(|panel| panel.anchor == index) {
                    with_paint(
                        &mut clipped,
                        &owner,
                        PaintRole::TextPanel,
                        None,
                        |backend| draw_text_panel(panel, backend),
                    )?;
                } else if let Some(panel) = free_guides.next_if(|panel| panel.anchor == index) {
                    panel.paint(&mut clipped, &owner, picking)?;
                } else if let Some(panel) = free_elements.next_if(|panel| panel.anchor == index) {
                    panel.paint(&mut clipped, &owner)?;
                } else if let Some((_, panel)) = free_fixed.next_if(|(anchor, _)| *anchor == index)
                {
                    let role = if panel.is_frozen() {
                        PaintRole::FrozenPanel
                    } else {
                        PaintRole::ImagePanel
                    };
                    with_paint(&mut clipped, &owner, role, None, |backend| {
                        backend.draw_fixed_content(panel)
                    })?;
                } else {
                    let dormant = matches!(
                        scope.canvas_topology().slots[index].as_ref(),
                        Some(CanvasAnchor::DormantLegend)
                    ) && matches!(
                        self.placements.payload(index),
                        Some(placement::Payload::Legend(legend))
                            if !matches!(
                                legend.source(),
                                crate::guides::LegendSource::Groups(_)
                            )
                    );
                    if !dormant {
                        return Err(Error::Render(
                            "accepted Canvas free panel has no paint owner".into(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn render_plot_content(
        &self,
        panel: &OwnedCanvasPlot,
        root: &Root<'_>,
        measured: &MeasuredOwnedPlan,
        backend: &mut dyn Backend,
        picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
    ) -> Result<(), Error> {
        use crate::decorations::apply;
        let plot = self.placements.plot(panel.anchor.0).ok_or_else(|| {
            Error::Render("composed canvas panel disappeared during render".into())
        })?;
        plot.configured_source_rows()?;
        crate::layout::interior::InteriorRoute::classify(plot.kind()).validate(plot)?;
        apply::draw_body(&panel.plot, plot, backend)?;
        apply::apply_axes(
            &panel.plot.layers.as_ref().expect("Canvas plot layers").axes,
            &panel.plot,
            backend,
        )?;
        let owner = &panel.plot.panel_path;
        if let Some((layer, legend)) = &panel.legend {
            with_paint(backend, owner, PaintRole::Legend, None, |backend| {
                with_layer(backend, layer, |backend| legend.draw(backend))
            })?;
        }
        for rail in &panel.plot.rails {
            rail.panel.paint(backend, &rail.owner, picking)?;
        }
        with_paint(backend, owner, PaintRole::Prose, None, |backend| {
            with_layer(backend, &panel.prose_layer, |backend| {
                panel.prose.draw_retained(backend)
            })
        })?;
        crate::orchestrator::insets::render_parent_insets(
            root,
            measured,
            &panel.plot.plot_id,
            panel.plot.result.layout.projection.panel_box(),
            backend,
            picking,
        )
    }

    fn preflight_shared_legend(
        root: CanvasScope<'_, '_>,
        measurement: &RootAssignment,
        panel: PixelRect,
        children: &mut crate::decorations::plan::children::ChildPlans,
        round: &crate::layout::kernel::FeedbackRound,
    ) -> Result<Vec<Option<Arc<crate::spec::PlotRenderResult>>>, Error> {
        let placement_count = root.canvas().placements.len();
        let mut probes = Vec::new();
        crate::layout::fit::reserve(&mut probes, placement_count, "shared guide body probes")?;
        probes.resize_with(placement_count, || None);
        for GridSlot(index) in &root.canvas_topology().producers {
            let index = *index;
            let Some(registered) = root.canvas_plot(index) else {
                continue;
            };
            let factory = root.plot_assignment_factory(measurement, &registered.scope.id)?;
            let entry = factory.assign(
                probe_allocation(
                    PlotMeasureDimensions {
                        canvas: measurement.measurement_size,
                        output_override: Some(measurement.measurement_size),
                    },
                    panel,
                    round,
                    &registered.scope.address,
                ),
                round,
                Some(MeasurementPhase::Legend),
            )?;
            let scope = FitScope::root();
            let guides = GuideConsumption {
                use_kind: root.canvas_guide_use(index, registered),
                ..SUPPRESSED_GUIDES
            };
            let context = factory.context(&entry, guides, &scope)?;
            let result = crate::layout::fit::measured(canvas_probe(
                &factory,
                &context,
                children,
                MeasurementPhase::Legend,
                round,
            ))
            .map_err(crate::layout::fit::PlanError::into_error)?;
            probes[index] = Some(result);
        }
        Ok(probes)
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the category probe consumes one existing assigned cell and its exact parent guide operands"
)]
fn category_probe(
    root: CanvasScope<'_, '_>,
    measurement: &RootAssignment,
    dimensions: PlotMeasureDimensions,
    cell: PixelRect,
    guides: GuideConsumption<'_>,
    children: &mut crate::decorations::plan::children::ChildPlans,
    index: usize,
    round: &crate::layout::kernel::FeedbackRound,
) -> Result<Vec<String>, Error> {
    let registered = root.canvas_plot(index).expect("prepared Canvas plot");
    if !matches!(
        registered.kind(),
        PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
    ) {
        return Err(Error::Data(
            "shared category labels are supported only by horizontal bar families".into(),
        ));
    }
    let factory = root.plot_assignment_factory(measurement, &registered.scope.id)?;
    let entry = factory.assign(
        probe_allocation(dimensions, cell, round, &registered.scope.address),
        round,
        Some(MeasurementPhase::Category),
    )?;
    let scope = FitScope::root();
    let context = factory.context(&entry, guides, &scope)?;
    plot_category_domain(&factory, &context, children, round)
}

fn probe_allocation(
    dimensions: PlotMeasureDimensions,
    cell: PixelRect,
    round: &crate::layout::kernel::FeedbackRound,
    owner: &crate::layout::ComponentAddress,
) -> PlotAllocationInputs {
    PlotAllocationInputs {
        dimensions,
        cell,
        frame: cell,
        body: cell,
        axis_label_width: cell.width(),
        content_height: false,
        fill_content_height: false,
        content_preference: None,
        insets: ParentInsets::consumed(round, owner),
        guide: GuideTrialAssignment {
            edge: crate::guides::LegendPosition::Auto,
            compact: false,
            allocation: None,
        },
    }
}

fn canvas_probe(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    context: &PlotMeasureContext<'_, '_>,
    children: &mut crate::decorations::plan::children::ChildPlans,
    phase: MeasurementPhase,
    round: &crate::layout::kernel::FeedbackRound,
) -> Result<FitOutcome<Arc<crate::spec::PlotRenderResult>>, Error> {
    let owner = &context.registered.scope.address;
    children.measure(context, owner, phase, round, || {
        crate::layout::fit::outcome(
            crate::orchestrator::measure_probe(
                factory,
                context.assignment.local.clone(),
                context.guides,
                context.fit_scope,
            )
            .map(|(_, result)| result),
        )
    })
}

fn plot_category_domain(
    factory: &PlotMeasureAssignmentFactory<'_, '_>,
    context: &PlotMeasureContext<'_, '_>,
    children: &mut crate::decorations::plan::children::ChildPlans,
    round: &crate::layout::kernel::FeedbackRound,
) -> Result<Vec<String>, Error> {
    let kind = context.registered.kind();
    if !matches!(
        kind,
        PlotKind::HorizontalBar | PlotKind::StackedHorizontalBar
    ) {
        return Err(Error::Data(
            "shared category labels are supported only by horizontal bar families".into(),
        ));
    }
    let result = crate::layout::fit::measured(canvas_probe(
        factory,
        context,
        children,
        MeasurementPhase::Category,
        round,
    ))
    .map_err(crate::layout::fit::PlanError::into_error)?;
    if result.y_domain != AxisDomain::Categorical {
        return Err(Error::Data(
            "shared category labels require a categorical y-axis".into(),
        ));
    }

    match &result.y_tick_keys {
        Some(keys) => crate::data::source::collect_source(
            keys.iter()
                .map(|key| crate::data::source::copy_source_string(key)),
        ),
        None => {
            crate::data::source::collect_source(result.layout.y_axis.ticks.iter().map(|tick| {
                crate::data::source::copy_source_string(
                    tick.label.required_source("category label")?,
                )
            }))
        }
    }
}

fn draw_canvas_headers(
    layer: &str,
    headers: &[CanvasHeaderPlan],
    backend: &mut dyn Backend,
) -> Result<(), Error> {
    with_layer(backend, layer, |backend| {
        for header in headers {
            backend.draw_layout_text(
                LayoutTextSlot::Decoration(header.role, header.start),
                header.text.placement,
                &header.text.plan,
            )?;
        }
        Ok(())
    })
}

pub(crate) fn draw_text_panel(
    panel: &TextPanelPlan,
    backend: &mut dyn Backend,
) -> Result<(), Error> {
    with_layer(backend, &panel.layer, |backend| {
        if let Some((title, placement)) = &panel.title {
            backend.draw_layout_text(LayoutTextSlot::TextPanelTitle, *placement, title.plan())?;
        }
        let (body, placement) = &panel.body;
        backend.draw_layout_text(LayoutTextSlot::TextPanelBody, *placement, body.plan())
    })
}

/// Clips every semantic paint batch of one free panel to its assigned box and
/// keeps panel surfaces and grid layers inline in current free-panel paint order.
pub(crate) struct FreePanelBackend<'a> {
    inner: &'a mut dyn Backend,
    clip: PixelRect,
    clip_open: bool,
}

impl<'a> FreePanelBackend<'a> {
    pub(crate) fn new(inner: &'a mut dyn Backend, clip: PixelRect) -> Self {
        Self {
            inner,
            clip,
            clip_open: false,
        }
    }
}

impl Backend for FreePanelBackend<'_> {
    fn draw_fixed_content(
        &mut self,
        content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        self.inner.draw_fixed_content(content)
    }

    fn draw_fixed_content_math(
        &mut self,
        content: &crate::composition::PlacedContent,
    ) -> Result<(), Error> {
        self.inner.draw_fixed_content_math(content)
    }

    fn draw_legend_ops_math(
        &mut self,
        ops: &[crate::orchestrator::elements_draw::DrawOp],
    ) -> Result<(), Error> {
        self.inner.draw_legend_ops_math(ops)
    }

    fn begin_composite_group(
        &mut self,
        opacity: f64,
        blend: crate::style::BlendMode,
        isolation: crate::style::Isolation,
    ) -> Result<(), Error> {
        self.inner.begin_composite_group(opacity, blend, isolation)
    }

    fn end_composite_group(&mut self) -> Result<(), Error> {
        self.inner.end_composite_group()
    }

    fn begin_path_clip(
        &mut self,
        svg_d: &str,
        fill_rule: crate::style::FillRule,
    ) -> Result<(), Error> {
        self.inner.begin_path_clip(svg_d, fill_rule)
    }

    fn draw_vector_path(
        &mut self,
        path: &crate::render::vector::CanonicalVectorPath,
    ) -> Result<(), Error> {
        self.inner.draw_vector_path(path)
    }

    fn draw_inline_image(
        &mut self,
        image: &crate::render::vector::CanonicalInlineImage,
    ) -> Result<(), Error> {
        self.inner.draw_inline_image(image)
    }

    fn begin_mark_tag(&mut self, tag: &crate::elements::primary_emit::PrimaryMarkTag) {
        self.inner.begin_mark_tag(tag);
    }

    fn hidden_label(
        &mut self,
        tag: &crate::elements::primary_emit::PrimaryMarkTag,
        size: f64,
    ) -> Result<(), Error> {
        self.inner.hidden_label(tag, size)
    }

    fn end_mark_tag(&mut self) {
        self.inner.end_mark_tag();
    }

    fn draw_scatter_tagged(
        &mut self,
        points: &[crate::render::backend::Point2D],
        style: &crate::render::backend::PointStyle,
        meta: &[crate::elements::drawn_store::ScatterPointMeta],
    ) -> Result<(), Error> {
        self.inner.draw_scatter_tagged(points, style, meta)
    }

    fn begin_pick_owner(&mut self, owner: u32) {
        self.inner.begin_pick_owner(owner);
    }

    fn end_pick_owner(&mut self) {
        self.inner.end_pick_owner();
    }

    fn draw_scatter_with_pick_owners(
        &mut self,
        points: &[crate::render::backend::Point2D],
        style: &crate::render::backend::PointStyle,
        owners: &[u32],
    ) -> Result<(), Error> {
        self.inner
            .draw_scatter_with_pick_owners(points, style, owners)
    }

    fn draw_canonical_scatter_with_pick_owners(
        &mut self,
        scatter: &crate::render::primitives::CanonicalScatter,
        owners: &[u32],
    ) -> Result<(), Error> {
        self.inner
            .draw_canonical_scatter_with_pick_owners(scatter, owners)
    }

    fn begin_paint_batch(&mut self, reference: &crate::layout::PaintBatchRef) -> Result<(), Error> {
        self.inner.begin_paint_batch(reference)?;
        if let Err(error) = self.inner.begin_clip(self.clip) {
            return crate::render::backend::finish_scope(
                Err(error),
                self.inner.end_paint_batch(),
                "free-panel paint batch",
            );
        }
        self.clip_open = true;
        Ok(())
    }

    fn end_paint_batch(&mut self) -> Result<(), Error> {
        let clip = if self.clip_open {
            self.clip_open = false;
            self.inner.end_clip()
        } else {
            Ok(())
        };
        crate::render::backend::finish_scope(clip, self.inner.end_paint_batch(), "free-panel clip")
    }

    fn draw_canonical_text(
        &mut self,
        text: &crate::render::primitives::CanonicalPlannedText,
    ) -> Result<(), Error> {
        self.inner.draw_canonical_text(text)
    }

    fn draw_canonical_bracket(
        &mut self,
        bracket: &crate::render::primitives::CanonicalPlannedBracket,
    ) -> Result<(), Error> {
        self.inner.draw_canonical_bracket(bracket)
    }

    fn draw_canonical_scatter(
        &mut self,
        scatter: &crate::render::primitives::CanonicalScatter,
    ) -> Result<(), Error> {
        self.inner.draw_canonical_scatter(scatter)
    }

    fn draw_canonical_line(
        &mut self,
        points: &[crate::render::coordinates::CanonicalPoint],
        style: &crate::render::primitives::CanonicalLineStyle,
    ) -> Result<(), Error> {
        self.inner.draw_canonical_line(points, style)
    }

    fn draw_canonical_polygon(
        &mut self,
        points: &[crate::render::coordinates::CanonicalPoint],
        style: &crate::render::primitives::CanonicalFillStyle,
    ) -> Result<(), Error> {
        self.inner.draw_canonical_polygon(points, style)
    }

    fn draw_canonical_gradient(
        &mut self,
        gradient: &crate::render::primitives::CanonicalGradientFill,
    ) -> Result<(), Error> {
        self.inner.draw_canonical_gradient(gradient)
    }

    fn begin_canonical_clip(
        &mut self,
        region: crate::render::coordinates::CanonicalBox,
    ) -> Result<(), Error> {
        self.inner.begin_canonical_clip(region)
    }

    fn draw_canonical_surface(
        &mut self,
        bounds: crate::render::coordinates::CanonicalBox,
        paint: crate::Color,
        role: crate::render::backend::SurfaceRole,
    ) -> Result<(), Error> {
        let role = match role {
            crate::render::backend::SurfaceRole::PlotPanel => {
                crate::render::backend::SurfaceRole::InlinePanel
            }
            other => other,
        };
        self.inner.draw_canonical_surface(bounds, paint, role)
    }

    fn draw_canonical_rounded_rect(
        &mut self,
        rounded: crate::render::coordinates::CanonicalRoundedBox,
    ) -> Result<(), Error> {
        self.inner.draw_canonical_rounded_rect(rounded)
    }

    fn begin(&mut self, width: f64, height: f64) -> Result<(), Error> {
        self.inner.begin(width, height)
    }

    fn begin_layer(&mut self, name: &str) -> Result<(), Error> {
        self.inner.begin_layer(name)
    }

    fn begin_layer_with_role(
        &mut self,
        name: &str,
        role: crate::render::backend::LayerRole,
    ) -> Result<(), Error> {
        let role = if role == crate::render::backend::LayerRole::Grid {
            crate::render::backend::LayerRole::Generic
        } else {
            role
        };
        self.inner.begin_layer_with_role(name, role)
    }

    fn end_layer(&mut self) -> Result<(), Error> {
        self.inner.end_layer()
    }

    fn begin_clip(&mut self, region: PixelRect) -> Result<(), Error> {
        self.inner.begin_clip(region)
    }

    fn end_clip(&mut self) -> Result<(), Error> {
        self.inner.end_clip()
    }

    fn draw_surface(
        &mut self,
        bounds: PixelRect,
        paint: crate::Color,
        role: crate::render::backend::SurfaceRole,
    ) -> Result<(), Error> {
        let role = match role {
            crate::render::backend::SurfaceRole::PlotPanel => {
                crate::render::backend::SurfaceRole::InlinePanel
            }
            other => other,
        };
        self.inner.draw_surface(bounds, paint, role)
    }

    fn draw_scatter(
        &mut self,
        points: &[crate::render::backend::Point2D],
        style: &crate::render::backend::PointStyle,
    ) -> Result<(), Error> {
        self.inner.draw_scatter(points, style)
    }

    fn draw_line(
        &mut self,
        points: &[crate::render::backend::Point2D],
        style: &crate::render::backend::LineStyle,
    ) -> Result<(), Error> {
        self.inner.draw_line(points, style)
    }

    fn draw_polygon(
        &mut self,
        points: &[crate::render::backend::Point2D],
        style: &crate::render::backend::FillStyle,
    ) -> Result<(), Error> {
        self.inner.draw_polygon(points, style)
    }

    fn draw_linear_gradient(
        &mut self,
        bounds: PixelRect,
        start: crate::render::backend::Point2D,
        end: crate::render::backend::Point2D,
        stops: &[crate::render::backend::GradientStop],
    ) -> Result<(), Error> {
        self.inner.draw_linear_gradient(bounds, start, end, stops)
    }

    fn draw_text(
        &mut self,
        position: crate::render::backend::Point2D,
        text: &str,
        style: &crate::render::backend::TextStyle,
    ) -> Result<(), Error> {
        self.inner.draw_text(position, text, style)
    }

    fn draw_layout_text(
        &mut self,
        slot: LayoutTextSlot,
        placement: crate::render::backend::PlannedTextPlacement,
        plan: &crate::layout::ResolvedTextPlan,
    ) -> Result<(), Error> {
        self.inner.draw_layout_text(slot, placement, plan)
    }

    fn hidden_layout_text(&mut self, slot: LayoutTextSlot, size: f64) -> Result<(), Error> {
        self.inner.hidden_layout_text(slot, size)
    }

    fn draw_element_text(
        &mut self,
        placement: crate::render::backend::PlannedTextPlacement,
        plan: &crate::layout::ResolvedTextPlan,
        capture: &crate::text::target::TextCapture,
    ) -> Result<(), Error> {
        self.inner.draw_element_text(placement, plan, capture)
    }

    fn draw_planned_text(
        &mut self,
        placement: crate::render::backend::PlannedTextPlacement,
        plan: &crate::layout::ResolvedTextPlan,
    ) -> Result<(), Error> {
        self.inner.draw_planned_text(placement, plan)
    }

    fn draw_frozen_text(
        &mut self,
        placement: crate::render::backend::PlannedTextPlacement,
        plan: &crate::layout::ResolvedTextPlan,
        fonts: &Arc<crate::font::canonical::FrozenFontRegistry>,
    ) -> Result<(), Error> {
        self.inner.draw_frozen_text(placement, plan, fonts)
    }

    fn draw_rounded_rect(
        &mut self,
        rect_x: f64,
        rect_y: f64,
        width: f64,
        height: f64,
        radius: f64,
        style: &crate::render::backend::FillStyle,
    ) -> Result<(), Error> {
        self.inner
            .draw_rounded_rect(rect_x, rect_y, width, height, radius, style)
    }

    fn draw_bracket(
        &mut self,
        bracket: &crate::render::backend::SignificanceBracket,
        style: &crate::render::backend::BracketStyle,
    ) -> Result<(), Error> {
        self.inner.draw_bracket(bracket, style)
    }

    fn draw_planned_bracket(
        &mut self,
        call: crate::render::backend::PlannedSignificanceCall<'_>,
    ) -> Result<(), Error> {
        self.inner.draw_planned_bracket(call)
    }

    fn end(&mut self) -> Result<(), Error> {
        self.inner.end()
    }
}

fn resolve_canvas_group_domain(
    root: CanvasScope<'_, '_>,
    group: &[crate::orchestrator::registration::PlotOccurrenceId],
    side: usize,
    kind: crate::layout::kernel::FeedbackKind,
    round: &crate::layout::kernel::FeedbackRound,
    axis: &str,
) -> Result<(f64, f64), Error> {
    let mut shared: Option<(f64, f64)> = None;
    for id in group {
        let registered = root.plot(id)?;
        let base = registered.axes.sources()[side]
            .base_seed
            .expect("prepared shared Canvas member")
            .pair();
        let range = round
            .feedback_domain(&registered.scope.address, kind)
            .map_or(base, |range| (base.0.min(range.0), base.1.max(range.1)));
        shared = Some(shared.map_or(range, |current| {
            (current.0.min(range.0), current.1.max(range.1))
        }));
    }
    let shared = shared.expect("validated nonempty shared range group");
    if !shared.0.is_finite() || !shared.1.is_finite() || shared.0 >= shared.1 {
        return Err(Error::Render(
            format!("Canvas shared {axis} domain must be finite and ascending").into(),
        ));
    }
    Ok(shared)
}

fn reserve_tick_span_entry<K, V>(
    entries: &mut std::collections::HashMap<K, V>,
    label: &str,
) -> Result<(), Error>
where
    K: Eq + std::hash::Hash,
{
    crate::operation::check()?;
    entries.try_reserve(1).map_err(|error| {
        Error::Render(format!("Canvas {label} cache reservation failed: {error}").into())
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "one shared tick span resolves rails, outside guide tracks, projection and the fallible view cache together"
)]
fn actual_tick_span(
    root: CanvasScope<'_, '_>,
    measurement: &crate::orchestrator::assignment::RootAssignment,
    cells: &[Option<PixelRect>],
    round: &crate::layout::kernel::FeedbackRound,
    id: &crate::orchestrator::registration::PlotOccurrenceId,
    axis: &crate::coordinates::AxisRef,
    cache: &mut std::collections::HashMap<usize, (f64, f64)>,
) -> Result<Option<f64>, Error> {
    let horizontal = match axis {
        crate::coordinates::AxisRef::X => true,
        crate::coordinates::AxisRef::Secondary { side, .. } => side.is_horizontal(),
        _ => false,
    };
    if let Some(&(width, height)) = cache.get(&id.slot) {
        let span = if horizontal { width } else { height };
        return Ok((span.is_finite() && span > 0.0).then_some(span.max(1.0)));
    }
    let registered = root.plot(id)?;
    let Some(canvas_slot) = registered.scope.canvas_slot else {
        return Ok(None);
    };
    let Some(rect) = cells.get(canvas_slot).copied().flatten() else {
        return Ok(None);
    };
    let factory = root.plot_assignment_factory(measurement, id)?;
    let domains = factory.entry_domains(round, None)?;
    let (x_range, y_range) = match domains {
        crate::orchestrator::assignment::AxisDomainAssignments::Pair([x, y])
        | crate::orchestrator::assignment::AxisDomainAssignments::Marginal {
            central: [x, y],
            ..
        } => (x.extent.pair(), y.extent.pair()),
        crate::orchestrator::assignment::AxisDomainAssignments::Matrix { .. } => {
            return Ok(None);
        }
    };
    let categories = [registered.axes.categories(0), registered.axes.categories(1)]
        .map(|categories| categories.map(|categories| categories.raw.len()));
    let layout = match crate::decorations::plan::prepare_plot_rail_layout(
        &factory,
        rect,
        Some([x_range, y_range]),
        round,
    )? {
        crate::layout::fit::FitOutcome::Measured(layout) => layout,
        crate::layout::fit::FitOutcome::Miss(_) => return Ok(None),
    };
    let minimum = layout.minimum;
    let frame = layout.split.as_ref().map_or(rect, |split| split.content);
    let assigned_gutters =
        crate::orchestrator::assignment::ParentInsets::consumed(round, &registered.scope.address)
            .assigned_gutters();
    let use_kind = root.canvas_guide_use(canvas_slot, registered);
    let role = if use_kind == crate::decorations::legend::discrete::scoped::GuideUse::Local {
        crate::decorations::plan::LegendRole::Panel
    } else {
        crate::decorations::plan::LegendRole::Suppressed
    };
    let local_guide = if role == crate::decorations::plan::LegendRole::Panel {
        registered.local_guide_slot()?
    } else {
        None
    };
    let plot = registered.source;
    let discrete_guide = if matches!(
        plot.kind(),
        crate::spec::PlotKind::Heatmap | crate::spec::PlotKind::Beeswarm
    ) {
        None
    } else {
        local_guide.as_ref()
    };
    let position = plot.legend_position_spec();
    let outside_legend = role == crate::decorations::plan::LegendRole::Panel
        && discrete_guide.is_some()
        && crate::orchestrator::registration::legend_policy(plot, Some(registered))
            != crate::spec::LegendPolicy::Hidden
        && (position == crate::spec::LegendPosition::Auto
            || crate::decorations::plan::is_outside(position));
    let legend_panel = if outside_legend {
        let guide = discrete_guide.expect("outside plot guide");
        match crate::decorations::plan::preview_outside_guide_panel(
            &factory,
            &guide.owner,
            &guide.descriptor,
            frame,
            minimum,
            false,
            position,
            round,
        )? {
            Some(panel) => Some(panel),
            None => return Ok(None),
        }
    } else {
        None
    };
    let body = if let Some(panel) = legend_panel {
        panel
    } else {
        PixelRect::new(
            frame.x0 + assigned_gutters[0],
            frame.x1 - assigned_gutters[1],
            frame.y0 + assigned_gutters[2],
            frame.y1 - assigned_gutters[3],
        )
    };
    if !body.width().is_finite()
        || !body.height().is_finite()
        || body.width() <= 0.0
        || body.height() <= 0.0
    {
        return Ok(None);
    }
    let projection = crate::layout::interior::coordinate::projection_for_panel_cached(
        registered,
        factory.intrinsic.projection_cache(),
        round.ordinal(),
        body,
        [x_range, y_range],
        categories,
    )?;
    let plot = projection.panel_box();
    let dimensions = (plot.width(), plot.height());
    reserve_tick_span_entry(cache, "shared tick span")?;
    cache.insert(id.slot, dimensions);
    let span = if horizontal {
        dimensions.0
    } else {
        dimensions.1
    };
    Ok((span.is_finite() && span > 0.0).then_some(span.max(1.0)))
}

fn native_plot_legend(
    plot: &crate::decorations::plan::MeasuredPlotPlan,
) -> Option<(std::sync::Arc<PreparedGuide>, GuidePlacement)> {
    if let Some(resolved) = &plot.legend {
        return Some((
            std::sync::Arc::clone(resolved.legend.descriptor()),
            resolved.legend.placement(),
        ));
    }
    let native = match plot.result.marks.as_deref().map(|marks| &marks.payload) {
        Some(crate::layout::interior::MarkPayload::Heatmap(payload))
            if payload.legend_draw().is_some() =>
        {
            plot.result
                .discrete_guide
                .clone()
                .map(|descriptor| (descriptor, GuidePlacement::Outside { horizontal: false }))
        }
        Some(crate::layout::interior::MarkPayload::Beeswarm(payload))
            if payload.legend_draw().is_some() =>
        {
            plot.result
                .discrete_guide
                .clone()
                .map(|descriptor| (descriptor, GuidePlacement::Outside { horizontal: false }))
        }
        Some(crate::layout::interior::MarkPayload::Matrix(_)) => {
            plot.result.self_managed_legend.as_ref().map(|legend| {
                (
                    std::sync::Arc::clone(legend.descriptor()),
                    legend.placement(),
                )
            })
        }
        _ => None,
    };
    native
}

fn reserve_captured_legend(
    panels: &mut Vec<(PanelPath, crate::decorations::legend::FrozenLegend)>,
    path: PanelPath,
    legend: &crate::decorations::legend::FrozenLegend,
) -> crate::Result<()> {
    crate::layout::fit::reserve_growth(panels, 1, "captured legends")?;
    panels.push((path, legend.clone()));
    Ok(())
}

fn push_plot_captured_legend(
    panels: &mut Vec<(PanelPath, crate::decorations::legend::FrozenLegend)>,
    plot: &crate::decorations::plan::MeasuredPlotPlan,
    legend: &crate::decorations::legend::FrozenLegend,
) -> crate::Result<()> {
    crate::operation::checkpoint()?;
    let owner = plot.panel_path.clone();
    if let Some(marks) = plot.result.marks.as_deref() {
        if let crate::layout::interior::MarkPayload::Marginal(payload) = &marks.payload {
            reserve_captured_legend(panels, owner.clone(), legend)?;
            for (region, _) in payload.layout_regions() {
                crate::operation::checkpoint()?;
                reserve_captured_legend(panels, owner.clone().marginal(region), legend)?;
            }
            return Ok(());
        }
    }
    reserve_captured_legend(panels, owner, legend)
}

fn capture_plot_insets(
    plan: &MeasuredOwnedPlan,
    panels: &mut Vec<(PanelPath, crate::decorations::legend::FrozenLegend)>,
    plot_id: &crate::orchestrator::registration::PlotOccurrenceId,
) -> crate::Result<()> {
    use crate::decorations::legend::FrozenLegend;
    let roots = plan.inset_roots_for(plot_id);
    if roots.is_empty() {
        return Ok(());
    }
    let mut stack = Vec::new();
    crate::layout::fit::reserve(&mut stack, roots.len(), "captured inset stack")?;
    for &index in roots.iter().rev() {
        crate::operation::check()?;
        stack.push(index);
    }
    while let Some(index) = stack.pop() {
        crate::operation::checkpoint()?;
        let node = plan.inset_plan(index);
        if let Some((descriptor, placement)) = native_plot_legend(&node.plot) {
            let legend = FrozenLegend::from_live(&descriptor, placement)?;
            push_plot_captured_legend(panels, &node.plot, &legend)?;
        }
        if !node.children.is_empty() {
            crate::layout::fit::reserve_growth(
                &mut stack,
                node.children.len(),
                "captured inset stack",
            )?;
            for &child in node.children.iter().rev() {
                crate::operation::check()?;
                stack.push(child);
            }
        }
    }
    Ok(())
}

fn source_canvas_plot<'a>(
    contents: &[Option<&'a OwnedCanvasPlan>],
    level: usize,
    index: usize,
) -> crate::Result<Option<&'a OwnedCanvasPlot>> {
    let Some(Some(content)) = contents.get(level).copied() else {
        return Err(Error::Render(
            "routed Canvas legend source level is missing".into(),
        ));
    };
    Ok(content
        .plots
        .binary_search_by_key(&index, |panel| panel.anchor.0)
        .ok()
        .map(|position| &content.plots[position]))
}

fn capture_route_legends(
    contents: &[Option<&OwnedCanvasPlan>],
    topology: &PreparedCanvasTopology,
    is_root: bool,
    panels: &mut Vec<(PanelPath, crate::decorations::legend::FrozenLegend)>,
    shared: &mut Option<crate::decorations::legend::FrozenLegend>,
) -> crate::Result<()> {
    use crate::decorations::legend::FrozenLegend;
    for (&source, &destination) in &topology.legend_routes.destinations {
        crate::operation::checkpoint()?;
        match source {
            guide_panel::Source::Shared => {
                if !is_root {
                    continue;
                }
                let Some(CanvasAnchor::Guide(panel)) =
                    topology.slots.get(destination).and_then(Option::as_ref)
                else {
                    continue;
                };
                let legend = FrozenLegend::from_live(panel.descriptor(), panel.placement())?;
                if shared.replace(legend).is_some() {
                    return Err(Error::Render(
                        "Canvas contains two actual shared legends".into(),
                    ));
                }
            }
            guide_panel::Source::Plot { level, index } => {
                let Some(source_plot) = source_canvas_plot(contents, level, index)? else {
                    return Err(Error::Render(
                        "routed Canvas legend source Plot is missing".into(),
                    ));
                };
                let Some(CanvasAnchor::Guide(guide)) =
                    topology.slots.get(destination).and_then(Option::as_ref)
                else {
                    continue;
                };
                let legend = FrozenLegend::from_live(guide.descriptor(), guide.placement())?;
                push_plot_captured_legend(panels, &source_plot.plot, &legend)?;
            }
        }
    }
    Ok(())
}

fn capture_level_legends(
    plan: &MeasuredOwnedPlan,
    contents: &[Option<&OwnedCanvasPlan>],
    level_content: &OwnedCanvasPlan,
    topology: &PreparedCanvasTopology,
    is_root: bool,
    panels: &mut Vec<(PanelPath, crate::decorations::legend::FrozenLegend)>,
    shared: &mut Option<crate::decorations::legend::FrozenLegend>,
) -> crate::Result<()> {
    use crate::decorations::legend::FrozenLegend;
    capture_route_legends(contents, topology, is_root, panels, shared)?;
    for panel in &level_content.plots {
        crate::operation::checkpoint()?;
        if !topology
            .legend_routes
            .claimed_plots
            .contains(&panel.anchor.0)
        {
            if let Some((descriptor, placement)) = native_plot_legend(&panel.plot) {
                let legend = FrozenLegend::from_live(&descriptor, placement)?;
                push_plot_captured_legend(panels, &panel.plot, &legend)?;
            }
        }
        capture_plot_insets(plan, panels, &panel.plot.plot_id)?;
    }
    if is_root {
        if let Some(slot) = &topology.shared_guide {
            let placement = level_content
                .shared_guide_placement
                .unwrap_or(GuidePlacement::Outside { horizontal: false });
            let legend = FrozenLegend::from_live(&slot.descriptor, placement)?;
            if shared.replace(legend).is_some() {
                return Err(Error::Render(
                    "Canvas contains two actual shared legends".into(),
                ));
            }
        }
    }
    Ok(())
}

/// Collect the callback-free final legends owned by this native output; the
/// Shared legend is retained from the root Canvas level only.
pub(crate) fn captured_legends(
    root: &Root<'_>,
    plan: &MeasuredOwnedPlan,
) -> crate::Result<Option<crate::decorations::legend::CapturedLegends>> {
    use crate::decorations::legend::FrozenLegend;
    match (&plan.content, root.source) {
        (MeasuredRootContent::Canvas(content), RootSource::Canvas(_)) => {
            let PreparedComposition::Canvas(root_topology) = &root.composition else {
                return Err(Error::Render(
                    "Canvas legend capture requires a Canvas root".into(),
                ));
            };
            let level_count = root.nested_canvases.len().checked_add(1).ok_or_else(|| {
                Error::Render("Canvas legend capture level count overflowed".into())
            })?;
            let mut contents: Vec<Option<&OwnedCanvasPlan>> = Vec::new();
            crate::layout::fit::reserve(&mut contents, level_count, "captured legend levels")?;
            crate::operation::checkpoint()?;
            contents.resize(level_count, None);
            let mut stack = Vec::new();
            crate::layout::fit::reserve(&mut stack, 1, "captured legend level stack")?;
            stack.push(content.as_ref());
            while let Some(level) = stack.pop() {
                crate::operation::checkpoint()?;
                let Some(slot) = contents.get_mut(level.level_id) else {
                    return Err(Error::Render(
                        "Canvas legend capture level is outside its tree".into(),
                    ));
                };
                if slot.replace(level).is_some() {
                    return Err(Error::Render(
                        "Canvas legend capture level is duplicated".into(),
                    ));
                }
                for nested in level.nested.iter().flatten() {
                    crate::operation::checkpoint()?;
                    crate::layout::fit::reserve_growth(
                        &mut stack,
                        1,
                        "captured legend level stack",
                    )?;
                    stack.push(&*nested.content);
                }
            }
            let mut panels = Vec::new();
            let mut shared: Option<FrozenLegend> = None;
            for (level_id, entry) in contents.iter().enumerate() {
                crate::operation::checkpoint()?;
                let Some(level_content) = *entry else {
                    return Err(Error::Render(
                        "nested Canvas plan has no prepared level".into(),
                    ));
                };
                let topology = if level_id == 0 {
                    root_topology
                } else {
                    let level = root
                        .nested_canvases
                        .get(level_id - 1)
                        .ok_or_else(|| Error::Render("nested Canvas level is missing".into()))?;
                    if level.id != level_id {
                        return Err(Error::Render(
                            "nested Canvas level identity does not match its position".into(),
                        ));
                    }
                    let PreparedComposition::Canvas(topology) = &level.composition else {
                        return Err(Error::Render(
                            "nested Canvas level has no Canvas topology".into(),
                        ));
                    };
                    topology
                };
                capture_level_legends(
                    plan,
                    &contents,
                    level_content,
                    topology,
                    level_id == 0,
                    &mut panels,
                    &mut shared,
                )?;
            }
            if panels.is_empty() && shared.is_none() {
                return Ok(None);
            }
            crate::decorations::legend::CapturedLegends::new(shared, panels).map(Some)
        }
        (MeasuredRootContent::Single { plot, .. }, RootSource::Plot(_)) => {
            let mut panels = Vec::new();
            if let Some((descriptor, placement)) = native_plot_legend(plot) {
                let legend = FrozenLegend::from_live(&descriptor, placement)?;
                push_plot_captured_legend(&mut panels, plot, &legend)?;
            }
            capture_plot_insets(plan, &mut panels, &plot.plot_id)?;
            if panels.is_empty() {
                return Ok(None);
            }
            crate::decorations::legend::CapturedLegends::new(None, panels).map(Some)
        }
        _ => Ok(None),
    }
}
