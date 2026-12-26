//! Operation-local measurement state, borrowed for one measurement round.

use crate::builder::PlotDescription;
use crate::decorations::legend::discrete::GuideSlot;
use crate::decorations::plan::children::ChildPlans;
use crate::decorations::title_block::plan::RootTitleBlockIntrinsics;
use crate::font::canonical::{OperationContext, SealedTextVerifier};
use crate::layout::kernel::{FeedbackRound, PreparedStage};
use crate::layout::{MeasuredLayout, RootRequest};
use crate::orchestrator::assignment::{
    AssignmentFactory, PlotMeasureAssignmentFactory, RootAssignment,
};
use crate::orchestrator::insets::PreparedInsets;
use crate::orchestrator::registration::{PlotOccurrenceId, PlotRegistration, RootIdentity};
use crate::text::TextService;
use crate::theme::ResolvedTheme;
use crate::{Canvas, Error};
use std::cell::{Cell, RefCell};

#[cfg(test)]
thread_local! {
    pub(crate) static FRAME_CACHE_READS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy)]
pub(crate) enum RootSource<'src> {
    Plot(&'src PlotDescription),
    Canvas(&'src Canvas),
}

/// An operation may own converted data, but a unitless plot keeps borrowing
/// its original description. Both branches enter the same layout lifecycle.
pub(crate) enum MeasurementRoot<'src> {
    Original(RootSource<'src>),
    Plot(Box<PlotDescription>),
    Canvas(Box<Canvas>),
}

impl<'src> MeasurementRoot<'src> {
    pub(crate) fn prepare(source: RootSource<'src>) -> crate::Result<Self> {
        Ok(match source {
            RootSource::Plot(plot) => plot.measured_copy()?.map(Self::Plot),
            RootSource::Canvas(canvas) => canvas.measured_copy()?.map(Self::Canvas),
        }
        .unwrap_or(Self::Original(source)))
    }

    pub(crate) fn source(&self) -> RootSource<'_> {
        match self {
            Self::Original(source) => *source,
            Self::Plot(plot) => RootSource::Plot(plot),
            Self::Canvas(canvas) => RootSource::Canvas(canvas),
        }
    }
}

impl RootSource<'_> {
    pub(crate) fn request(&self) -> RootRequest {
        match self {
            Self::Plot(source) => source.sizing_request(),
            Self::Canvas(source) => source.sizing_request(),
        }
    }
}

#[expect(
    clippy::struct_field_names,
    reason = "root_appearance and root_text distinguish root-owned appearance and title-block intrinsics from per-plot state and text services"
)]
pub(crate) struct Root<'src> {
    pub(crate) source: RootSource<'src>,
    pub(crate) identity: RootIdentity,
    pub(crate) operation: OperationContext,
    pub(crate) next_candidate: Cell<usize>,
    pub(crate) root_appearance: ResolvedTheme,
    pub(crate) floating_guides: crate::canvas::guide_panel::FloatingGuides,
    pub(crate) plots: Vec<PlotRegistration<'src>>,
    pub(crate) scientific_results: std::sync::Arc<[crate::stats::ScientificResultEntry]>,
    pub(crate) composition: PreparedComposition,
    pub(crate) census: crate::layout::PreparedTextCensus,
    pub(crate) root_text: RootTitleBlockIntrinsics,
    pub(crate) text: TextService,
    pub(crate) plot_intrinsics: Vec<(PlotOccurrenceId, PlotIntrinsics)>,
    pub(crate) composition_intrinsics: CompositionIntrinsics,
    pub(crate) insets: PreparedInsets,
    pub(crate) nested_canvases: Vec<crate::canvas::PreparedCanvasLevel<'src>>,
    pub(crate) canvas_children: Vec<Option<usize>>,
    pub(crate) caches: RefCell<RootLayoutCaches>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "Canvas topology holds root-once range/tick sharing tables without heap indirection on match sites"
)]
pub(crate) enum PreparedComposition {
    Table(Box<crate::canvas::table::TableLayout>),
    Single { plot_id: PlotOccurrenceId },
    Facets(PreparedFacetTopology),
    Canvas(PreparedCanvasTopology),
}

pub(crate) enum CanvasHeaderRole {
    Column,
    Row,
    RowTitle,
}

pub(crate) struct CanvasHeaderSource {
    pub(crate) role: CanvasHeaderRole,
    pub(crate) declaration: usize,
}

pub(crate) type CanvasSecondaryRangeList = std::collections::HashMap<
    crate::coordinates::AxisRef,
    crate::orchestrator::assignment::SharedSecondaryRange,
>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreparedGridLineSource {
    Standalone,
    SelfAxis { side: usize },
    CanvasPlot { source_slot: usize, side: usize },
}

pub(crate) struct PreparedPlotGridLines {
    /// Declaration index is retained for sparse break and non-numeric inputs.
    pub(crate) sources: Vec<(usize, PreparedGridLineSource)>,
    pub(crate) deferred: bool,
}

#[derive(Default)]
pub(crate) struct CanvasDomains {
    pub(crate) range_groups: Vec<Vec<PlotOccurrenceId>>,
    pub(crate) y_range_groups: Vec<Vec<PlotOccurrenceId>>,
    /// Batch-wide shared range-group indices keyed by actual plot slot.
    pub(crate) x_group_index_by_slot: std::collections::HashMap<usize, usize>,
    pub(crate) y_group_index_by_slot: std::collections::HashMap<usize, usize>,
    /// Once-per-round resolved shared destinations read by every member assignment.
    pub(crate) x_group_domains: std::sync::Mutex<Vec<Option<crate::canvas::measurements::Domain>>>,
    pub(crate) y_group_domains: std::sync::Mutex<Vec<Option<crate::canvas::measurements::Domain>>>,
}

impl CanvasDomains {
    /// The group cache is already in display coordinates, including Forest exponents.
    pub(crate) fn extent(
        &self,
        plot: &PlotRegistration<'_>,
        side: usize,
    ) -> Result<(f64, f64), Error> {
        let (indices, domains) = if side == 0 {
            (&self.x_group_index_by_slot, &self.x_group_domains)
        } else {
            (&self.y_group_index_by_slot, &self.y_group_domains)
        };
        let index = indices[&plot.scope.id.slot];
        let cache = domains.lock().map_err(|_| {
            Error::Render("Canvas shared domain cache synchronization failed".into())
        })?;
        let range = cache
            .get(index)
            .ok_or_else(|| Error::Render("Canvas shared domain cache is missing".into()))?;
        match range {
            Some(domain) => domain.in_unit(plot.source.payload.axes[side].effective_unit()),
            None => Ok(plot.axes.ranges()[side]),
        }
    }
}

/// A local level retains its own domain table inline. Only declarations that
/// descend into a child need a shared table and separate sibling gutter index.
pub(crate) enum CanvasRanges {
    Local(CanvasDomains),
    Tree {
        domains: std::sync::Arc<CanvasDomains>,
        gutters: Vec<Vec<PlotOccurrenceId>>,
        gutter_by_slot: std::collections::HashMap<usize, usize>,
    },
}

impl PreparedCanvasTopology {
    pub(crate) fn domains(&self) -> &CanvasDomains {
        match &self.ranges {
            CanvasRanges::Local(domains) => domains,
            CanvasRanges::Tree { domains, .. } => domains,
        }
    }

    pub(crate) fn gutter_groups(&self) -> &[Vec<PlotOccurrenceId>] {
        match &self.ranges {
            CanvasRanges::Local(domains) => &domains.range_groups,
            CanvasRanges::Tree { gutters, .. } => gutters,
        }
    }

    pub(crate) fn gutter_group(&self, slot: usize) -> Option<usize> {
        match &self.ranges {
            CanvasRanges::Local(domains) => domains.x_group_index_by_slot.get(&slot),
            CanvasRanges::Tree { gutter_by_slot, .. } => gutter_by_slot.get(&slot),
        }
        .copied()
    }
}

pub(crate) struct PreparedCanvasTopology {
    pub(crate) crossings: crate::canvas::faceted::Crossings,
    pub(crate) facet_tracks: crate::canvas::FacetTrackCache,
    pub(crate) slots: Vec<Option<CanvasAnchor>>,
    pub(crate) producers: Vec<GridSlot>,
    pub(crate) headers: Vec<CanvasHeaderSource>,
    pub(crate) ranges: CanvasRanges,
    pub(crate) tree_ticks:
        Vec<std::sync::Arc<crate::orchestrator::shared_ticks::CanvasSharedTickGroup>>,
    /// Prepared direct-panel alignment constraints, indexed by primary axis (X, Y).
    pub(crate) alignment_groups: crate::canvas::PreparedAlignment,
    pub(crate) tick_groups:
        Vec<std::sync::Arc<crate::orchestrator::shared_ticks::CanvasSharedTickGroup>>,
    pub(crate) category_bands: Vec<Vec<PlotOccurrenceId>>,
    /// After the census, only the automatic outside track remains here.
    /// A routed guide moves into `slots` before sizing.
    pub(crate) shared_guide: Option<GuideSlot>,
    pub(crate) legend_routes: crate::canvas::guide_panel::LegendRoutes,
    pub(crate) plot_grid_lines: Vec<usize>,
    pub(crate) cross_level_borrows: bool,
}

pub(crate) type FacetProducer = (GridSlot, PlotOccurrenceId);

pub(crate) struct PreparedFacetTopology {
    pub(crate) canvas_domains: Option<std::sync::Arc<CanvasDomains>>,
    pub(crate) appearance: Box<crate::theme::ResolvedTheme>,
    pub(crate) address: crate::layout::ComponentAddress,
    pub(crate) owner: crate::layout::PanelPath,
    pub(crate) rows: usize,
    pub(crate) columns: usize,
    pub(crate) producers: Vec<FacetProducer>,
    pub(crate) empty: Vec<super::facets::EmptyCell>,
    pub(crate) shared_axis_members: [Vec<PlotOccurrenceId>; 2],
    pub(crate) shared_titles_from: PlotOccurrenceId,
    pub(crate) parent_guide: Option<GuideSlot>,
}

pub(crate) enum CompositionIntrinsics {
    Single,
    Facets,
    Canvas {
        panels: Vec<Option<crate::canvas::PanelIntrinsics>>,
        prose: Vec<(PlotOccurrenceId, RootTitleBlockIntrinsics)>,
    },
}

impl<'src> Root<'src> {
    pub(crate) fn prepare(
        source: RootSource<'src>,
        stage: &mut PreparedStage<'_>,
    ) -> Result<Self, Error> {
        match source {
            RootSource::Plot(source) => super::lifecycle::prepare_plot_root(source, stage),
            RootSource::Canvas(source) => source.prepare_root(stage),
        }
    }

    pub(crate) fn request(&self) -> crate::text::TextRequestContext<'_, 'src> {
        crate::text::TextRequestContext::new(&self.root_appearance, &self.text)
    }

    pub(crate) fn assignment_factory(&self) -> AssignmentFactory<'_> {
        AssignmentFactory {
            identity: &self.identity,
            next_candidate: &self.next_candidate,
            original_request: self.source.request(),
        }
    }

    pub(crate) fn inset_roots(&self, id: &PlotOccurrenceId) -> &[usize] {
        self.insets.roots_for(id)
    }

    pub(crate) fn inset_level(
        &self,
        index: usize,
    ) -> &crate::orchestrator::insets::PreparedInsetLevel {
        &self.insets.levels[index]
    }

    pub(crate) fn plot(&self, id: &PlotOccurrenceId) -> Result<&PlotRegistration<'src>, Error> {
        self.plots
            .get(id.slot)
            .filter(|plot| plot.scope.id == *id)
            .ok_or_else(|| {
                Error::Render("row source belongs to a different source or operation".into())
            })
    }

    pub(crate) fn plot_intrinsic(&self, id: &PlotOccurrenceId) -> Result<&PlotIntrinsics, Error> {
        self.plot_intrinsics
            .get(id.slot)
            .filter(|(found, _)| found == id)
            .map(|(_, intrinsic)| intrinsic)
            .ok_or_else(|| Error::Render("prepared plot intrinsic scope missing".into()))
    }

    pub(crate) fn plot_composition(
        &self,
        registered: &PlotRegistration<'_>,
    ) -> &PreparedComposition {
        if let Some(level) = registered.scope.inset_partition {
            self.inset_level(level).partition()
        } else {
            match (
                registered.scope.canvas_slot,
                registered.scope.numeric_owner.canvas_occurrence,
            ) {
                (Some(slot), Some(level)) if registered.source.has_facets() => {
                    let parent = if level == 0 {
                        &self.composition
                    } else {
                        &self.nested_canvases[level - 1].composition
                    };
                    let PreparedComposition::Canvas(canvas) = parent else {
                        unreachable!("mounted facet parent")
                    };
                    let Some(CanvasAnchor::Facets(facets)) = &canvas.slots[slot] else {
                        unreachable!("mounted facet topology")
                    };
                    facets.as_ref()
                }
                _ => &self.composition,
            }
        }
    }

    pub(crate) fn plot_assignment_factory<'v>(
        &'v self,
        root: &'v RootAssignment,
        plot_id: &PlotOccurrenceId,
    ) -> Result<PlotMeasureAssignmentFactory<'v, 'src>, Error> {
        let registered = self.plot(plot_id)?;
        let composition = self.plot_composition(registered);
        Ok(PlotMeasureAssignmentFactory {
            issuer: self.assignment_factory(),
            root,
            registered,
            text: &self.text,
            canvas: match self.source {
                RootSource::Canvas(source) => Some(source),
                RootSource::Plot(_) => None,
            },
            operation: &self.operation,
            intrinsic: self.plot_intrinsic(plot_id)?,
            registrations: &self.plots,
            composition,
        })
    }

    pub(crate) fn sealed_verifier(&self) -> Result<SealedTextVerifier<'_>, Error> {
        Ok(SealedTextVerifier::new(
            self.text.prepared_font_environment()?,
        ))
    }

    pub(crate) fn measure(
        &self,
        assigned: RootRequest,
        round: &mut FeedbackRound,
    ) -> Result<MeasuredLayout<super::plan::MeasuredOwnedPlan>, Error> {
        let mut caches = self.caches.borrow_mut();
        let RootLayoutCaches {
            children,
            heights,
            frames,
        } = &mut *caches;
        let mut inset_measurements = super::insets::MeasuredInsets::default();
        let mut plan = match self.source {
            RootSource::Plot(source) => super::lifecycle::measure_plot_root(
                self, source, assigned, round, children, frames,
            )?,
            RootSource::Canvas(source) => source.measure_root(
                self,
                assigned,
                round,
                children,
                heights,
                &mut inset_measurements,
            )?,
        };
        super::insets::measure_plan_insets(inset_measurements, self, &mut plan, round, children)?;
        children.finish_round(round);
        Ok(MeasuredLayout::new(plan.size, plan))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct GridSlot(pub(crate) usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BorrowedAxisTarget {
    pub(crate) source_slot: usize,
    pub(crate) side: usize,
}

pub(crate) enum PreparedAxisAnchor {
    Standalone(Vec<crate::layout::DisplayTick>),
    Borrowed(BorrowedAxisTarget),
}

pub(crate) enum CanvasAnchor {
    Facets(Box<PreparedComposition>),
    Axis(PreparedAxisAnchor),
    Plot(crate::orchestrator::registration::PlotOccurrenceId),
    /// A declared Canvas legend route with no effective source on this preparation.
    DormantLegend,
    Text,
    Table(std::sync::Arc<crate::canvas::table::TableSource>),
    Guide(Box<crate::canvas::guide_panel::GuidePanel>),
    Element,
    Fixed,
}

impl PreparedFacetTopology {
    /// Registration appends a row partition's occupied producers as one
    /// uninterrupted batch, irrespective of holes in the displayed grid.
    pub(crate) fn plot_slots(&self) -> Option<std::ops::Range<usize>> {
        let first = self.producers.first()?.1.slot;
        let end = self.producers.last()?.1.slot + 1;
        debug_assert_eq!(end - first, self.producers.len());
        Some(first..end)
    }
}

impl CanvasAnchor {
    pub(crate) fn plot_slots(&self) -> Option<std::ops::Range<usize>> {
        match self {
            Self::Plot(id) => Some(id.slot..id.slot + 1),
            Self::Facets(content) => {
                let PreparedComposition::Facets(grid) = content.as_ref() else {
                    unreachable!("row partition")
                };
                grid.plot_slots()
            }
            _ => None,
        }
    }
}

/// One occurrence's post-font analysis. Native readers retain their original
/// lazy initialization; scientific axes own no measurement state.
#[derive(Debug)]
pub(crate) struct PlotIntrinsics {
    kind: PlotIntrinsicKind,
    rails: std::sync::OnceLock<crate::canvas::plot_rail::PlotRailSet>,
    projections: crate::layout::interior::coordinate::ProjectionCache,
    rail_layouts: crate::layout::rail::PlotRailLayoutCache,
    outside_guides: crate::decorations::plan::OutsideGuideCache,
}

#[derive(Debug)]
pub(crate) enum PlotIntrinsicKind {
    None,
    Coordinate {
        value: std::sync::OnceLock<Box<crate::layout::interior::coordinate::Intrinsics>>,
    },
    Heatmap {
        value: std::sync::OnceLock<Box<crate::plots::heatmap::HeatmapIntrinsicCache>>,
    },
}

impl PlotIntrinsics {
    pub(crate) fn for_kind(kind: crate::plots::PlotKind) -> Self {
        let kind = match kind {
            crate::plots::PlotKind::Matrix => PlotIntrinsicKind::None,
            crate::plots::PlotKind::Heatmap | crate::plots::PlotKind::ConfusionMatrix => {
                PlotIntrinsicKind::Heatmap {
                    value: std::sync::OnceLock::new(),
                }
            }
            _ => PlotIntrinsicKind::Coordinate {
                value: std::sync::OnceLock::new(),
            },
        };
        Self {
            kind,
            rails: std::sync::OnceLock::new(),
            projections: crate::layout::interior::coordinate::ProjectionCache::new(),
            rail_layouts: crate::layout::rail::PlotRailLayoutCache::new(),
            outside_guides: crate::decorations::plan::OutsideGuideCache::new(),
        }
    }

    pub(crate) fn kind(&self) -> &PlotIntrinsicKind {
        &self.kind
    }

    pub(crate) fn rail_set(&self) -> Option<&crate::canvas::plot_rail::PlotRailSet> {
        self.rails.get()
    }

    pub(crate) fn projection_cache(&self) -> &crate::layout::interior::coordinate::ProjectionCache {
        &self.projections
    }

    pub(crate) fn rail_layout_cache(&self) -> &crate::layout::rail::PlotRailLayoutCache {
        &self.rail_layouts
    }

    pub(crate) fn outside_guide_cache(&self) -> &crate::decorations::plan::OutsideGuideCache {
        &self.outside_guides
    }

    pub(crate) fn set_rails(
        &self,
        rails: crate::canvas::plot_rail::PlotRailSet,
    ) -> Result<(), Error> {
        self.rails.set(rails).map_err(|_| {
            crate::Error::Render("Plot component rail intrinsics were already prepared".into())
        })
    }
}

pub(crate) struct PlotIntrinsicInputs<'v, 'src> {
    pub(crate) registered: &'v crate::orchestrator::registration::PlotRegistration<'src>,
    pub(crate) request: crate::text::TextRequestContext<'v, 'src>,
    pub(crate) operation: &'v crate::font::canonical::OperationContext,
    pub(crate) y_visible: bool,
    pub(crate) diagnostic_scope: Option<&'v str>,
}

pub(crate) fn coordinate_intrinsic<'a>(
    slot: &'a PlotIntrinsics,
    input: &PlotIntrinsicInputs<'_, '_>,
) -> Result<&'a crate::layout::interior::coordinate::Intrinsics, crate::Error> {
    crate::layout::interior::coordinate::Intrinsics::prepare(slot, input)
}

pub(crate) fn prepare_plot_rail_intrinsics(
    slot: &PlotIntrinsics,
    plots: &[crate::orchestrator::registration::PlotRegistration<'_>],
    input: &PlotIntrinsicInputs<'_, '_>,
) -> Result<(), crate::Error> {
    let rails = slot.rail_set().ok_or_else(|| {
        crate::Error::Render("Plot component rail declarations were not prepared".into())
    })?;
    rails.prepare_intrinsics(plots, &input.request, input.operation)
}

pub(crate) fn prepare_plot_intrinsics(
    slot: &PlotIntrinsics,
    input: &PlotIntrinsicInputs<'_, '_>,
) -> Result<(), crate::Error> {
    let kind = input.registered.source.kind();
    if crate::layout::interior::InteriorRoute::classify(kind).is_coordinate() {
        coordinate_intrinsic(slot, input)?;
    } else if kind.uses_heatmap() {
        if !matches!(
            input.registered.family,
            crate::orchestrator::registration::PreparedFamily::Heatmap(_)
        ) {
            return Err(crate::Error::Render(
                "prepared heatmap intrinsic scope missing".into(),
            ));
        }
        crate::plots::heatmap::heatmap_minima(slot, input)?;
    }
    Ok(())
}

pub(crate) fn intrinsic_inputs<'v, 'src>(
    registered: Option<&'v crate::orchestrator::registration::PlotRegistration<'src>>,
    request: &crate::text::TextRequestContext<'v, 'src>,
    operation: &'v crate::font::canonical::OperationContext,
) -> Result<PlotIntrinsicInputs<'v, 'src>, crate::Error> {
    Ok(PlotIntrinsicInputs {
        registered: registered.ok_or_else(|| {
            crate::Error::Render("native coordinate panel requires root-prepared axes".into())
        })?,
        request: *request,
        operation,
        y_visible: crate::orchestrator::registration::axis_tick_labels_visible(registered, 1),
        diagnostic_scope: crate::orchestrator::registration::render_name(registered),
    })
}
pub(crate) struct RootLayoutCaches {
    pub(crate) children: ChildPlans,
    pub(crate) heights: crate::canvas::HeightMeasurements,
    pub(crate) frames: Option<CachedRootFrame>,
}

pub(crate) struct CachedRootFrame {
    pub(crate) prose: [crate::Text; 3],
    pub(crate) dimensions: (f64, f64),
    pub(crate) minimum: [u64; 2],
    pub(crate) frame: std::sync::Arc<crate::layout::RootFramePlan>,
}

impl RootLayoutCaches {
    pub(crate) fn new(children: ChildPlans) -> Self {
        Self {
            children,
            heights: crate::canvas::HeightMeasurements::default(),
            frames: None,
        }
    }
}
