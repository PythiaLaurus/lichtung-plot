//! One-canvas chart lifecycle and immutable standalone scene planning.

use crate::Error;

use super::assignment::{
    GuideTrialAssignment, ParentInsets, PlotAllocationInputs, PlotMeasureDimensions, RootAssignment,
};
use super::plan::{MeasuredOwnedPlan, MeasuredRootContent};
use super::registration::PlotRegistration;
use super::root::{CachedRootFrame, RootLayoutCaches};
use super::root::{CompositionIntrinsics, PreparedComposition, Root, RootSource};
use super::{capture_calls, validate_text_replay_plan, TextReplayPlan};
#[cfg(test)]
use crate::builder::Plot;
use crate::builder::PlotDescription;
use crate::decorations::plan::MeasuredPlotPlan;
use crate::layout::{PaintRole, PanelPath, PixelRect};
use crate::render::backend::{with_paint, Backend};
#[cfg(test)]
use crate::spec::PlotRenderResult;
use crate::spec::{DecorationMode, PlotKind};
use crate::text::{TextRequestContext, TextService};
use crate::theme::ResolvedTheme;

// Budget the next synchronous descent, including error unwinding. Debug
// builds retain large layout and font-shaping frames across nested calls.
pub(crate) enum RenderStack {
    NativeRoot,
    CanvasPlots,
    CanvasChild,
    ElementExpansion,
}

impl RenderStack {
    pub(crate) fn check(self) -> Result<(), Error> {
        let kib = if cfg!(debug_assertions) {
            match self {
                Self::NativeRoot => 640,
                Self::CanvasPlots => 704,
                Self::CanvasChild => 384,
                // A marker or custom unit retains the current emitter
                // while preparing and painting its returned elements.
                Self::ElementExpansion => 192,
            }
        } else {
            192
        };
        if stacker::remaining_stack().is_some_and(|remaining| remaining < kib * 1024) {
            return Err(Error::Render(
                "insufficient thread stack space for nested native rendering".into(),
            ));
        }
        Ok(())
    }
}

pub(crate) fn plan_scene(
    source: RootSource<'_>,
) -> Result<crate::layout::FrozenRoot<TextReplayPlan>, Error> {
    plan_scene_captured(
        source,
        false,
        false,
        &crate::decorations::legend::build::SharedLegendBuilds::default(),
    )
    .map(|(frozen, _, _, _)| frozen)
}

pub(crate) fn layout_report(source: RootSource<'_>) -> crate::Result<crate::layout::LayoutReport> {
    Ok(plan_scene(source)?
        .plan()
        .layout_report
        .clone()
        .expect("native accepted layout"))
}

type PlannedSceneCapture = (
    crate::layout::FrozenRoot<TextReplayPlan>,
    std::sync::Arc<[crate::stats::ScientificResultEntry]>,
    Option<crate::elements::picking::PickCollector>,
    crate::elements::drawn::DrawnCollector,
);

type RenderedSceneCapture = (
    crate::scene::RenderedScene,
    std::sync::Arc<[crate::stats::ScientificResultEntry]>,
    Option<crate::elements::picking::PickCollector>,
);

fn plan_scene_captured(
    source: RootSource<'_>,
    capture_results: bool,
    capture_picking: bool,
    builds: &crate::decorations::legend::build::SharedLegendBuilds,
) -> Result<PlannedSceneCapture, Error> {
    // Preflight and layout readback enter here too, including callback reentry.
    RenderStack::NativeRoot.check()?;
    let measurements = super::root::MeasurementRoot::prepare(source)?;
    let source = measurements.source();
    let mut results = std::sync::Arc::from([]);
    let (frozen, collector, drawn) = crate::layout::kernel::plan_root_with_shared_builds(
        source.request(),
        capture_results,
        capture_picking,
        builds.clone(),
        |stage| Root::prepare(source, stage),
        Root::measure,
        |root, size, plan, stage| {
            let _ = &root.census;
            size.dimensions()?;
            results = root.scientific_results.clone();
            let verifier = root.sealed_verifier()?;
            super::capture_selected(root, plan, &verifier, stage)
        },
    )?;
    validate_scene(source, &frozen)?;
    Ok((frozen, results, collector, drawn))
}

fn validate_scene(
    source: RootSource<'_>,
    frozen: &crate::layout::FrozenRoot<TextReplayPlan>,
) -> crate::Result<()> {
    let (width, height) = frozen.size().layout_dimensions()?;
    validate_text_replay_plan(
        width,
        height,
        frozen.plan(),
        match source {
            RootSource::Plot(_) => "prepared plot Null replay",
            RootSource::Canvas(_) => "prepared canvas Null replay",
        },
    )?;
    crate::operation::checkpoint()?;
    Ok(())
}

pub(crate) fn freeze_frame(
    stages: crate::layout::kernel::RootStages,
    root: Root<'_>,
    measured: crate::layout::MeasuredLayout<MeasuredOwnedPlan>,
) -> crate::Result<crate::Output> {
    let source = root.source;
    let (frozen, collector, drawn) = stages.freeze(root, measured, |root, size, plan, stage| {
        size.dimensions()?;
        let verifier = root.sealed_verifier()?;
        super::capture_selected(root, plan, &verifier, stage)
    })?;
    validate_scene(source, &frozen)?;
    let (scene, _, _) = replay_scene(source, (frozen, std::sync::Arc::from([]), collector, drawn))?;
    Ok(crate::Output::new(scene))
}

pub(crate) fn render_scene(source: RootSource<'_>) -> Result<crate::scene::RenderedScene, Error> {
    render_scene_captured(
        source,
        false,
        false,
        &crate::decorations::legend::build::SharedLegendBuilds::default(),
    )
    .map(|(scene, _, _)| scene)
}

pub(crate) fn render_scene_with_builds(
    source: RootSource<'_>,
    builds: &crate::decorations::legend::build::SharedLegendBuilds,
    picks: Option<&mut crate::elements::picking::PickCollector>,
) -> Result<crate::scene::RenderedScene, Error> {
    let (scene, _, collector) = render_scene_captured(source, false, picks.is_some(), builds)?;
    if let (Some(target), Some(collector)) = (picks, collector) {
        *target = collector;
    }
    Ok(scene)
}

pub(crate) fn render_scene_with_results(
    source: RootSource<'_>,
) -> Result<crate::stats::RenderWithResults, Error> {
    let (scene, results, _) = render_scene_captured(
        source,
        true,
        false,
        &crate::decorations::legend::build::SharedLegendBuilds::default(),
    )?;
    Ok(crate::stats::RenderWithResults::new(
        crate::Output::new(scene),
        results,
    ))
}

pub(crate) fn render_scene_for_picking(
    source: RootSource<'_>,
) -> Result<crate::elements::PickFrame, Error> {
    let (scene, _, collector) = render_scene_captured(
        source,
        false,
        true,
        &crate::decorations::legend::build::SharedLegendBuilds::default(),
    )?;
    let output = crate::Output::new(scene);
    collector
        .unwrap_or_else(crate::elements::picking::PickCollector::new)
        .finish(output)
}

fn render_scene_captured(
    source: RootSource<'_>,
    capture_results: bool,
    capture_picking: bool,
    builds: &crate::decorations::legend::build::SharedLegendBuilds,
) -> Result<RenderedSceneCapture, Error> {
    replay_scene(
        source,
        plan_scene_captured(source, capture_results, capture_picking, builds)?,
    )
}

fn replay_scene(
    source: RootSource<'_>,
    capture: PlannedSceneCapture,
) -> Result<RenderedSceneCapture, Error> {
    let (frozen, results, mut collector, drawn) = capture;
    let (width, height) = frozen.size().layout_dimensions()?;
    let mut backend = frozen.plan().take_svg_backend()?;
    #[cfg(test)]
    if matches!(source, RootSource::Plot(_)) {
        super::FINAL_PLOT_RENDER_CALLS.with(|calls| calls.set(calls.get() + 1));
    }
    frozen.plan().replay(
        width,
        height,
        &mut backend,
        match source {
            RootSource::Plot(_) => "prepared plot scene replay",
            RootSource::Canvas(_) => "prepared canvas scene replay",
        },
    )?;
    let mut scene = crate::scene::RenderedScene::planned(
        frozen.size(),
        backend.into_output(),
        Some(frozen.plan()),
    )?
    .with_layout_texts(frozen.plan().layout_texts.clone())
    .with_layout_report(
        frozen
            .plan()
            .layout_report
            .clone()
            .expect("native accepted layout"),
    )
    .with_captured_legends(frozen.plan().captured_legends.clone());
    let frozen_fonts = scene.native_frozen_fonts();
    scene = scene.with_drawn_registry(drawn.finish(frozen_fonts.clone()));
    if let Some(col) = collector.as_mut() {
        let axes = std::mem::take(&mut col.placed_axes);
        col.set_scene(
            frozen
                .plan()
                .replay_picks(width, height, frozen_fonts, axes)?,
        );
    }
    crate::operation::phase(crate::errors::OperationPhase::Publish)?;
    Ok((scene, results, collector))
}

#[expect(
    clippy::too_many_lines,
    reason = "captures winning scopes alongside existing frozen projections and paint"
)]
pub(crate) fn capture_selected(
    root: &Root<'_>,
    mut plan: MeasuredOwnedPlan,
    verifier: &crate::font::canonical::SealedTextVerifier<'_>,
    stage: &mut crate::layout::kernel::FinalStage<'_>,
) -> Result<TextReplayPlan, Error> {
    let canvases = || {
        let outer = match root.source {
            RootSource::Canvas(canvas) => Some(canvas),
            RootSource::Plot(_) => None,
        };
        outer
            .into_iter()
            .chain(root.nested_canvases.iter().map(|level| level.canvas))
    };
    if let MeasuredRootContent::Canvas(content) = &mut plan.content {
        if canvases().any(crate::Canvas::collects_axes) {
            content.collect_selected_axes(root)?;
        }
    }
    let mut has_placements = canvases().any(crate::Canvas::has_free_placements);
    for plot in &root.plots {
        crate::operation::check()?;
        let placements = plot.source.floating_components_spec();
        has_placements |= !placements.is_empty();
    }
    let legends = crate::canvas::captured_legends(root, &plan)?.map(std::sync::Arc::new);
    let mut color_scales = Vec::new();
    let (winning_panels, projection_index) = capture_winning_panel_projections(
        root,
        &plan,
        has_placements,
        legends.as_deref(),
        &mut color_scales,
    )?;
    {
        let mut guard = root
            .operation
            .drawn_collector
            .lock()
            .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?;
        guard.set_panels(std::sync::Arc::clone(&winning_panels));
        guard.color_scales = color_scales;
    }
    let provisional_report = if has_placements {
        Some(crate::layout::LayoutReport::capture(root, &plan, &[])?)
    } else {
        None
    };
    let needs_drawn_entries = has_placements && canvases().any(crate::Canvas::has_live_placements);
    let retained_fonts = if needs_drawn_entries {
        Some(verifier.retain_fonts().map_err(Error::from)?)
    } else {
        None
    };
    let placement_context = crate::canvas::CanvasPlacementContext::new(
        provisional_report.as_ref(),
        &winning_panels,
        projection_index.as_ref(),
        retained_fonts.as_ref(),
        &root.floating_guides,
    );
    let mut replay = capture_calls(
        plan.size,
        verifier,
        stage,
        retained_fonts.clone(),
        crate::text::target::LayoutTexts::new(root.legend_destinations()?),
        legends,
        |backend| {
            let (width, height) = plan.size.layout_dimensions()?;
            let picking = root.operation.pick_collector.as_deref();
            match root.source {
                RootSource::Plot(source) => {
                    render_plot_scene(
                        root,
                        source,
                        source.kind(),
                        width,
                        height,
                        &plan,
                        &placement_context,
                        backend,
                        picking,
                    )?;
                }
                RootSource::Canvas(source) => source.render_planned_canvas(
                    root,
                    &plan,
                    width,
                    height,
                    &placement_context,
                    backend,
                    picking,
                )?,
            }
            let captured_free_nodes = placement_context.complete_native(root, backend)?;
            let mut report =
                crate::layout::LayoutReport::capture(root, &plan, &captured_free_nodes)?;
            placement_context.complete_plots(root, &mut report, backend)?;
            let mut drawn = root
                .operation
                .drawn_collector
                .lock()
                .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?;
            report.label_repels = std::mem::take(&mut drawn.label_repels).into();
            Ok(Some(report))
        },
    )?;
    replay.semantics.declarations(root)?;
    let color_scales = std::mem::take(
        &mut root
            .operation
            .drawn_collector
            .lock()
            .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?
            .color_scales,
    );
    replay.color_scales = (!color_scales.is_empty()).then(|| color_scales.into());
    Ok(replay)
}

#[expect(
    clippy::too_many_lines,
    reason = "collects all plot projections, Canvas level ids and recursive inset panels in one traversal"
)]
fn capture_winning_panel_projections(
    root: &Root<'_>,
    plan: &MeasuredOwnedPlan,
    build_projection_index: bool,
    legends: Option<&crate::decorations::legend::CapturedLegends>,
    color_scales: &mut Vec<crate::output::audit::FrozenColorScale>,
) -> Result<
    (
        std::sync::Arc<[crate::elements::drawn::CapturedPanelProjection]>,
        Option<crate::elements::drawn::ProjectionIndex>,
    ),
    Error,
> {
    use crate::elements::drawn::{CapturedPanelProjection, PanelAxisKind, ProjectionIndex};
    use crate::elements::projection::PanelProjectionMetadata;
    use crate::layout::interior::MarkPayload;

    fn push_panel(
        panels: &mut Vec<CapturedPanelProjection>,
        panel_levels: &mut Option<Vec<usize>>,
        level_id: usize,
        panel: CapturedPanelProjection,
    ) -> Result<(), Error> {
        if panels.len() == panels.capacity() {
            let additional = panels.len().max(8);
            crate::data::source::reserve_source(panels, additional)?;
            if let Some(levels) = panel_levels.as_mut() {
                crate::data::source::reserve_source(levels, additional)?;
            }
        }
        panels.push(panel);
        if let Some(levels) = panel_levels.as_mut() {
            levels.push(level_id);
        }
        Ok(())
    }

    let root_size = plan.size.layout_dimensions()?;
    let mut panels = Vec::new();
    let mut panel_levels = build_projection_index.then(Vec::new);
    let mut push_plot = |level_id: usize, plot: &MeasuredPlotPlan| -> Result<(), Error> {
        let registered = root.plot(&plot.plot_id)?;
        registered.capture_color_scales(&plot.panel_path, legends, color_scales)?;
        // A layout rectangle alone cannot supply project/unproject coordinates.
        if registered.family.as_ref().is_axisless() {
            return Ok(());
        }
        let root_id = || panel_root_id(registered, &plot.result);
        match plot.result.marks.as_deref().map(|marks| &marks.payload) {
            Some(MarkPayload::Matrix(mp)) => {
                for (xk, yk, proj) in mp.region_projections() {
                    push_panel(
                        &mut panels,
                        &mut panel_levels,
                        level_id,
                        CapturedPanelProjection {
                            panel: plot.panel_path.clone().matrix(xk.clone(), yk.clone()),
                            projection: std::panic::AssertUnwindSafe(proj.clone()),
                            root_size,
                            root_id: root_id(),
                            axis_kinds: [PanelAxisKind::Numeric; 2],
                            metadata: PanelProjectionMetadata::empty(),
                        },
                    )?;
                }
            }
            Some(MarkPayload::Marginal(mp)) => {
                for (region, proj) in mp.region_projections() {
                    push_panel(
                        &mut panels,
                        &mut panel_levels,
                        level_id,
                        CapturedPanelProjection {
                            panel: plot.panel_path.clone().marginal(region),
                            projection: std::panic::AssertUnwindSafe(proj.clone()),
                            root_size,
                            root_id: root_id(),
                            axis_kinds: [PanelAxisKind::Numeric; 2],
                            metadata: PanelProjectionMetadata::empty(),
                        },
                    )?;
                }
            }
            _ => {
                push_panel(
                    &mut panels,
                    &mut panel_levels,
                    level_id,
                    capture_panel_projection(
                        registered,
                        &plot.result,
                        plot.panel_path.clone(),
                        root_size,
                    )?,
                )?;
            }
        }
        Ok(())
    };
    let mut emit_plot = |level_id: usize, plot: &MeasuredPlotPlan| -> Result<(), Error> {
        push_plot(level_id, plot)?;
        let roots = plan.inset_roots_for(&plot.plot_id);
        if roots.is_empty() {
            return Ok(());
        }
        let mut stack: Vec<usize> = Vec::new();
        crate::data::source::reserve_source(&mut stack, roots.len())?;
        for &index in roots.iter().rev() {
            crate::operation::check()?;
            stack.push(index);
        }
        while let Some(index) = stack.pop() {
            crate::operation::check()?;
            let node = plan.inset_plan(index);
            for producer in node.plots() {
                crate::operation::check()?;
                push_plot(level_id, producer)?;
            }
            if !node.children.is_empty() {
                crate::layout::fit::reserve_growth(
                    &mut stack,
                    node.children.len(),
                    "winning inset projection traversal stack",
                )?;
            }
            for &(_, child) in node.children.iter().rev() {
                crate::operation::check()?;
                stack.push(child);
            }
        }
        Ok(())
    };
    match &plan.content {
        MeasuredRootContent::Table(_) => {}
        MeasuredRootContent::Single { plot, .. } => emit_plot(0, plot)?,
        MeasuredRootContent::Facets(facets) => {
            for plot in facets.plots() {
                emit_plot(0, plot)?;
            }
        }
        MeasuredRootContent::Canvas(canvas) => {
            canvas.visit_plots(&mut emit_plot)?;
        }
    }
    let panels: std::sync::Arc<[CapturedPanelProjection]> = panels.into();
    let Some(panel_levels) = panel_levels else {
        return Ok((panels, None));
    };
    let parents = canvas_level_parents(root)?;
    let index = ProjectionIndex::new(&panels, &panel_levels, parents.len(), &parents)?;
    Ok((panels, Some(index)))
}

fn canvas_level_parents(root: &Root<'_>) -> Result<Vec<Option<usize>>, Error> {
    let len = root
        .nested_canvases
        .len()
        .checked_add(1)
        .ok_or_else(|| Error::Render("Canvas level count overflowed".into()))?;
    let mut parents = Vec::new();
    crate::layout::fit::reserve(&mut parents, len, "Canvas level parents")?;
    crate::operation::checkpoint()?;
    parents.resize(len, None);
    for &child in root.canvas_children.iter().flatten() {
        crate::operation::checkpoint()?;
        let id = child
            .checked_add(1)
            .ok_or_else(|| Error::Render("Canvas level id overflowed".into()))?;
        *parents
            .get_mut(id)
            .ok_or_else(|| Error::Render("Canvas level id is outside its tree".into()))? = Some(0);
    }
    for level in &root.nested_canvases {
        crate::operation::checkpoint()?;
        if level.id >= len {
            return Err(Error::Render("Canvas level id is outside its tree".into()));
        }
        for &child in level.children.iter().flatten() {
            crate::operation::checkpoint()?;
            let id = child
                .checked_add(1)
                .ok_or_else(|| Error::Render("Canvas level id overflowed".into()))?;
            *parents
                .get_mut(id)
                .ok_or_else(|| Error::Render("Canvas level id is outside its tree".into()))? =
                Some(level.id);
        }
    }
    Ok(parents)
}

fn panel_root_id(
    registered: &PlotRegistration<'_>,
    result: &crate::spec::PlotRenderResult,
) -> crate::data::InstanceId {
    result.primary_context.as_ref().map_or_else(
        || registered.source.identity.clone(),
        |ctx| ctx.root_id.clone(),
    )
}

/// Use the mappings measured for this assignment both for attached annotations
/// with explicit axes and for later placements borrowing the winning panel.
pub(super) fn capture_panel_projection(
    registered: &PlotRegistration<'_>,
    result: &crate::spec::PlotRenderResult,
    panel: crate::layout::PanelPath,
    root_size: (f64, f64),
) -> Result<crate::elements::drawn::CapturedPanelProjection, Error> {
    Ok(crate::elements::drawn::CapturedPanelProjection {
        panel,
        projection: std::panic::AssertUnwindSafe(result.layout.projection.clone()),
        root_size,
        root_id: panel_root_id(registered, result),
        axis_kinds: panel_axis_kinds(registered, result),
        metadata: crate::elements::projection::PanelProjectionMetadata::capture(
            registered,
            &result.layout,
            result.secondary_axes.clone(),
            &result.frozen_primary_scaled,
            result.borrowed_axes.as_deref(),
        )?,
    })
}

fn panel_axis_kinds(
    registered: &PlotRegistration<'_>,
    result: &crate::spec::PlotRenderResult,
) -> [crate::elements::drawn::PanelAxisKind; 2] {
    use crate::elements::drawn::PanelAxisKind;

    let mut axis_kinds = [PanelAxisKind::Numeric; 2];
    if let Some(axes_owner) = registered.axes.coordinate() {
        let srcs = axes_owner.sources();
        for side in 0..2 {
            if let Some(temp) = &srcs[side].temporal {
                axis_kinds[side] = PanelAxisKind::Temporal(temp.kind);
            } else if srcs[side].categories.is_some() {
                axis_kinds[side] = PanelAxisKind::Categorical;
            }
        }
    }
    let domains = [result.x_domain, result.y_domain];
    let cat_counts = result.layout.projection.category_counts();
    for side in 0..2 {
        if domains[side] == crate::spec::AxisDomain::Categorical || cat_counts[side].is_some() {
            axis_kinds[side] = PanelAxisKind::Categorical;
        }
    }
    if registered.family.as_ref().is_axisless() {
        axis_kinds = [PanelAxisKind::Unprojected; 2];
    }
    if let super::registration::FamilyRef::Drawing(prepared) = registered.family.as_ref() {
        for (side, kind) in axis_kinds.iter_mut().enumerate() {
            if !registered.primary_has_domain(side) {
                *kind = PanelAxisKind::Unprojected;
            }
        }
        if prepared.x_categories.is_some() {
            axis_kinds[0] = PanelAxisKind::Categorical;
        }
        if prepared.y_categories.is_some() {
            axis_kinds[1] = PanelAxisKind::Categorical;
        }
    }
    axis_kinds
}

pub(super) fn measure_plot_root(
    root: &Root<'_>,
    source: &PlotDescription,
    assigned: crate::layout::RootRequest,
    round: &mut crate::layout::kernel::FeedbackRound,
    children: &mut crate::decorations::plan::children::ChildPlans,
    frames: &mut Option<CachedRootFrame>,
) -> Result<MeasuredOwnedPlan, Error> {
    let request = root.request();
    let route = crate::layout::interior::InteriorRoute::classify(source.kind());
    if let PreparedComposition::Table(table) = &root.composition {
        return super::table::measure(root, table, assigned, round);
    }
    let size = if let Some(size) = assigned.exact_size() {
        size
    } else {
        route.validate(source)?;
        match &root.composition {
            PreparedComposition::Facets(topology) => {
                super::facets::natural_size(source, root, topology, &request, assigned, round)?
            }
            PreparedComposition::Single { plot_id } => crate::layout::interior::sizing::plot_size(
                root.plot(plot_id)?,
                root.plot_intrinsic(plot_id)?,
                &root.operation,
                &request,
                assigned,
                round,
            )?,
            PreparedComposition::Canvas(_) | PreparedComposition::Table(_) => {
                unreachable!("scientific Plot composition")
            }
        }
    };
    let (width, _) = size.layout_dimensions()?;
    root.root_text
        .check_width(
            root.root_appearance.root_inner_width(width)?,
            &crate::layout::fit::FitScope::root(),
        )
        .map_err(crate::layout::fit::PlanError::into_error)?;
    route.validate(source)?;
    let mut measurement = root.assignment_factory().assign(size);
    if assigned.exact_size().is_some() && measurement.request.automatic_height() {
        measurement.request = assigned;
    }
    match &root.composition {
        PreparedComposition::Facets(topology) => super::facets::OwnedFacetPlan::measure(
            source,
            root,
            topology,
            measurement,
            &request,
            round,
            children,
            assigned.automatic_height(),
            None,
        )
        .map_err(crate::layout::fit::PlanError::into_error),
        PreparedComposition::Single { plot_id } => {
            let registered = root.plot(plot_id)?;
            let intrinsic = root.plot_intrinsic(plot_id)?;
            let frame = cached_root_frame(
                registered,
                size,
                &request,
                intrinsic,
                &root.operation,
                frames,
            )?;
            measure_single_plot(root, registered, measurement, &request, frame, round)
        }
        PreparedComposition::Canvas(_) | PreparedComposition::Table(_) => {
            unreachable!("scientific Plot composition")
        }
    }
}

pub(super) fn prepare_plot_root<'src>(
    source: &'src PlotDescription,
    prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
) -> Result<Root<'src>, Error> {
    prepare_plot_root_with_theme(source, source.resolve_theme()?, prepared_stage)
}

pub(super) fn prepare_plot_root_with_theme<'src>(
    source: &'src PlotDescription,
    theme: ResolvedTheme,
    prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
) -> Result<Root<'src>, Error> {
    if source.kind() == PlotKind::Table {
        return super::table::prepare(source, theme, prepared_stage);
    }
    register_plot(source, theme, prepared_stage)?.finish(prepared_stage)
}

/// Native family results, before text and layout observe the axis domains.
pub(crate) enum RegisteredRoot<'src> {
    Plot(Box<PlotScience<'src>>),
    Canvas(Box<crate::canvas::CanvasRegistration<'src>>),
    Table(Box<Root<'src>>),
}

impl<'src> RegisteredRoot<'src> {
    pub(crate) fn prepare(
        source: RootSource<'src>,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> crate::Result<Self> {
        match source {
            RootSource::Plot(plot) if plot.kind() == PlotKind::Table => {
                super::table::prepare(plot, plot.resolve_theme()?, stage)
                    .map(Box::new)
                    .map(Self::Table)
            }
            RootSource::Plot(plot) => register_plot(plot, plot.resolve_theme()?, stage)
                .map(Box::new)
                .map(Self::Plot),
            RootSource::Canvas(canvas) => {
                canvas.register_root(stage).map(Box::new).map(Self::Canvas)
            }
        }
    }

    pub(crate) fn plots_mut(&mut self) -> &mut [PlotRegistration<'src>] {
        match self {
            Self::Plot(plot) => &mut plot.plots,
            Self::Canvas(canvas) => canvas.plots_mut(),
            Self::Table(_) => &mut [],
        }
    }

    pub(crate) fn finish(
        self,
        stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> crate::Result<Root<'src>> {
        match self {
            Self::Plot(plot) => plot.finish(stage),
            Self::Canvas(canvas) => canvas.finish(stage),
            Self::Table(table) => Ok(*table),
        }
    }
}

pub(crate) struct PlotScience<'src> {
    source: &'src PlotDescription,
    theme: ResolvedTheme,
    text: TextService,
    composition: PreparedComposition,
    root_guide: Option<std::sync::Arc<crate::decorations::legend::discrete::PreparedGuide>>,
    parent_count: usize,
    insets: super::insets::PreparedInsets,
    plots: Vec<PlotRegistration<'src>>,
    claims: Option<crate::canvas::guide_panel::Claims>,
}

fn register_plot<'src>(
    source: &'src PlotDescription,
    theme: ResolvedTheme,
    prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
) -> crate::Result<PlotScience<'src>> {
    let claims = crate::canvas::guide_panel::Claims::standalone(source)?;
    let text = TextService::default();
    source.validate_configuration(source.kind())?;
    let (registry, composition) =
        crate::plots::shared_x::prepare_plot(source, &prepared_stage.operation(), &theme)?;
    let mut science =
        register_families(source, theme, text, registry, composition, prepared_stage)?;
    science.claims = Some(claims);
    Ok(science)
}

fn register_families<'src>(
    source: &'src PlotDescription,
    theme: ResolvedTheme,
    text: TextService,
    mut registry: crate::orchestrator::registration::PlotRegistryBuilder<'src>,
    mut composition: PreparedComposition,
    prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
) -> Result<PlotScience<'src>, Error> {
    let facet_guide = source
        .has_facets()
        .then(|| {
            super::prepare_discrete_guide(
                source,
                &theme,
                &mut registry.panels,
                &prepared_stage.operation(),
            )
        })
        .transpose()?;
    let root_guide = if source.has_facets() {
        facet_guide
            .as_ref()
            .and_then(|guide| guide.descriptor.clone())
    } else {
        crate::layout::interior::guide::prepare_discrete_guides(
            source,
            &mut registry.panels,
            &prepared_stage.operation(),
            None,
            None,
        )?
    };
    if let PreparedComposition::Facets(topology) = &mut composition {
        topology.parent_guide = root_guide
            .as_ref()
            .map(|descriptor| {
                crate::decorations::legend::discrete::GuideSlot::new(
                    descriptor.clone(),
                    &crate::layout::ComponentAddress::root(),
                    source.legend_position_spec(),
                )
            })
            .transpose()?;
    }
    let parent_count = registry.panels.len();
    let mut insets = super::insets::PreparedInsets::default();
    if source.has_scientific_children() {
        let operation = prepared_stage.operation();
        for slot in 0..parent_count {
            super::insets::prepare_children(slot, &mut registry, &operation, &mut insets)?;
        }
    }
    let mut plots = registry.finish()?;
    crate::canvas::axis::resolve_standalone_rails(&mut plots)?;
    crate::layout::panel::validate_local_grid_lines(&mut plots)?;
    Ok(PlotScience {
        source,
        theme,
        text,
        composition,
        root_guide,
        parent_count,
        insets,
        plots,
        claims: None,
    })
}

impl<'src> PlotScience<'src> {
    #[expect(
        clippy::too_many_lines,
        reason = "the font census and intrinsic summaries consume the same registered axes"
    )]
    fn finish(
        self,
        prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> crate::Result<Root<'src>> {
        let Self {
            source,
            mut theme,
            text,
            mut composition,
            root_guide,
            parent_count,
            mut insets,
            mut plots,
            claims,
        } = self;
        let request = TextRequestContext::new(&theme, &text);
        let scientific_results = super::science::collect(&plots, &prepared_stage.operation())?;
        let plot_intrinsics = crate::data::source::collect_source(plots.iter().map(|plot| {
            Ok((
                plot.scope.id.clone(),
                super::root::PlotIntrinsics::for_kind(plot.source.kind()),
            ))
        }))?;
        {
            let operation = prepared_stage.operation();
            for (registered, (_, intrinsic)) in plots.iter().zip(&plot_intrinsics) {
                crate::operation::check()?;
                let rails = crate::canvas::plot_rail::PlotRailSet::prepare(
                    source.sizing_request(),
                    registered,
                    &plots,
                    &operation,
                )?;
                intrinsic.set_rails(rails)?;
            }
        }
        let rails = match &composition {
            PreparedComposition::Single { plot_id } => {
                let intrinsic = plot_intrinsics
                    .get(plot_id.slot)
                    .filter(|(id, _)| id == plot_id)
                    .map(|(_, intrinsic)| intrinsic)
                    .ok_or_else(|| Error::Render("prepared plot intrinsic scope missing".into()))?;
                Some(intrinsic.rail_set().ok_or_else(|| {
                    Error::Render("Plot component rail declarations were not prepared".into())
                })?)
            }
            PreparedComposition::Table(_)
            | PreparedComposition::Facets(_)
            | PreparedComposition::Canvas(_) => None,
        };
        let mut requirements = crate::layout::foundational_plot_requirements(
            Some(&plots[..parent_count]),
            root_guide.as_ref(),
            source,
            source.kind(),
            &request,
            &crate::layout::ComponentAddress::root(),
            true,
            true,
            true,
            Some(prepared_stage),
            rails.map(|rails| (rails, plots.as_slice())),
        )?;
        if let PreparedComposition::Facets(topology) = &composition {
            topology.append_rail_requirements(
                &plots,
                &plot_intrinsics,
                &request,
                &mut requirements,
                prepared_stage,
            )?;
            topology.append_empty_requirements(
                source,
                &request,
                &mut requirements,
                prepared_stage,
            )?;
        }
        crate::layout::PreparedTextRequirement::append_preference_metrics(
            &mut requirements,
            &request,
            &crate::layout::ComponentAddress::root(),
            prepared_stage,
        )?;
        super::insets::append_text_requirements(
            &insets,
            &plots,
            &plot_intrinsics,
            &text,
            &mut requirements,
            prepared_stage,
        )?;
        let census = text.prepare_font_environment_from_requirements(
            requirements,
            prepared_stage,
            "prepared text census",
        )?;
        // Scientific preparation and the font census are complete. No
        // parent width has been allocated when these summaries are retained.
        crate::layout::interior::InteriorRoute::classify(source.kind()).validate(source)?;
        for (registered, (_, intrinsic)) in plots.iter().zip(&plot_intrinsics) {
            let inputs = super::root::PlotIntrinsicInputs {
                registered,
                request: TextRequestContext {
                    theme: &registered.appearance,
                    ..request
                },
                operation: &prepared_stage.operation(),
                diagnostic_scope: registered.scope.render_name.as_deref(),
                y_visible: registered.policy.axis_text.tick_labels[1],
            };
            super::root::prepare_plot_rail_intrinsics(intrinsic, &plots, &inputs)?;
            if registered.axes.coordinate().is_none() {
                continue;
            }
            super::root::prepare_plot_intrinsics(intrinsic, &inputs)?;
        }
        let root_text =
            crate::decorations::title_block::plan::RootTitleBlockPlan::intrinsic_widths(
                &request,
                source.prose(),
                None,
            )?;
        super::insets::prepare_root_text_intrinsics(
            &mut insets,
            &plots,
            &plot_intrinsics,
            &text,
            &prepared_stage.operation(),
        )?;
        // Resolve the root frame independently of the registered plot's
        // appearance, which still owns natural preferences and child styles.
        if let PreparedComposition::Single { plot_id } = &composition {
            if crate::plots::drawing::borderless_root(&plots[plot_id.slot]) {
                theme.composition = theme
                    .composition
                    .clone()
                    .root_padding(crate::layout::Insets::zero())?;
            }
        }
        let floating_guides = if let Some(claims) = claims {
            claims.install(&mut plots, &mut [], Some(&mut composition), &mut insets)?
        } else {
            crate::canvas::guide_panel::FloatingGuides::default()
        };
        Ok(Root {
            source: RootSource::Plot(source),
            floating_guides,
            identity: prepared_stage.operation().root_identity(),
            next_candidate: std::cell::Cell::new(0),
            operation: prepared_stage.operation(),
            plots,
            scientific_results,
            plot_intrinsics,
            composition,
            composition_intrinsics: if source.has_facets() {
                CompositionIntrinsics::Facets
            } else {
                CompositionIntrinsics::Single
            },
            insets,
            nested_canvases: Vec::new(),
            canvas_children: Vec::new(),
            root_appearance: theme,
            text,
            census,
            root_text,
            caches: std::cell::RefCell::new(RootLayoutCaches::new(
                crate::decorations::plan::children::ChildPlans::facets(),
            )),
        })
    }
}

/// Continue a fixture's real, already completed scientific registry at the
/// original guide/census/font boundary. No statistics or scope is prepared here.
#[cfg(test)]
pub(crate) fn complete_prepared_plot_for_test<'src>(
    source: &'src PlotDescription,
    appearance: ResolvedTheme,
    registry: crate::orchestrator::registration::PlotRegistryBuilder<'src>,
    composition: PreparedComposition,
    stage: &mut crate::layout::kernel::PreparedStage<'_>,
) -> Result<Root<'src>, Error> {
    register_families(
        source,
        appearance,
        TextService::default(),
        registry,
        composition,
        stage,
    )?
    .finish(stage)
}

/// Keep producer fixtures inside the production prepare/font/measure operation.
/// Only owning results, scalar observations and liveness witnesses may escape.
#[cfg(test)]
pub(crate) fn with_prepared_plot_for_test<T>(
    source: &Plot,
    appearance: &TextRequestContext<'_, '_>,
    configure: impl FnOnce(
        &mut crate::orchestrator::registration::PlotRegistryBuilder<'_>,
    ) -> Result<(), Error>,
    visit: impl FnOnce(
        &PlotDescription,
        &Root<'_>,
        &TextRequestContext<'_, '_>,
        &crate::font::canonical::OperationContext,
        &mut crate::layout::kernel::FeedbackRound,
    ) -> T,
) -> Result<T, Error> {
    let mut visit = Some(visit);
    let mut result = None;
    let sizing = match source.description().sizing_request() {
        exact @ crate::layout::RootRequest::ExactSize(_) => exact,
        _ => crate::layout::RootRequest::size(1., 1.),
    };
    crate::layout::plan_root(
        sizing,
        |stage| {
            let theme = appearance.theme.clone();
            let text = TextService::default();
            source.description().validate_configuration(source.kind())?;
            let (mut registry, composition) = crate::plots::shared_x::prepare_plot(
                source.description(),
                &stage.operation(),
                &theme,
            )?;
            configure(&mut registry)?;
            register_families(
                source.description(),
                theme,
                text,
                registry,
                composition,
                stage,
            )?
            .finish(stage)
        },
        |prepared, assigned, round| {
            assigned.assigned_size()?.dimensions()?;
            crate::layout::interior::InteriorRoute::classify(source.kind())
                .validate(source.description())?;
            let request = prepared.request();
            result = Some(visit.take().expect("one feedback-free producer fixture")(
                source.description(),
                prepared,
                &request,
                &prepared.operation,
                round,
            ));
            Ok(crate::layout::MeasuredLayout::new(
                assigned.assigned_size()?,
                (),
            ))
        },
        |_, _, (), _| Ok(()),
    )?;
    Ok(result.expect("producer fixture was measured"))
}

pub(crate) fn cached_root_frame(
    registered: &PlotRegistration<'_>,
    size: crate::layout::RootSize,
    request: &TextRequestContext<'_, '_>,
    intrinsic: &super::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    frames: &mut Option<CachedRootFrame>,
) -> Result<std::sync::Arc<crate::layout::RootFramePlan>, Error> {
    let source = registered.source;
    let dimensions = size.layout_dimensions()?;
    #[cfg(test)]
    super::root::FRAME_CACHE_READS.with(|events| events.borrow_mut().push("dimensions"));
    let minimum = crate::layout::interior::intrinsic_body_minimum(
        registered,
        crate::builder::RootFrameDomainInput::Prepared,
        intrinsic,
        operation,
        request,
    )?;
    let minimum = [minimum.0.to_bits(), minimum.1.to_bits()];
    #[cfg(test)]
    super::root::FRAME_CACHE_READS.with(|events| events.borrow_mut().push("minimum"));

    if let Some(cached) = frames.as_ref() {
        if cached.dimensions == dimensions
            && cached.minimum == minimum
            && source.same_prose(&cached.prose)
        {
            #[cfg(test)]
            super::root::FRAME_CACHE_READS.with(|events| events.borrow_mut().push("hit"));
            return Ok(std::sync::Arc::clone(&cached.frame));
        }
    }
    let frame = crate::builder::measure_root_frame(
        registered,
        size,
        crate::builder::RootFrameDomainInput::Prepared,
        request,
        intrinsic,
        operation,
        &crate::layout::fit::FitScope::root(),
    )
    .map_err(crate::layout::fit::PlanError::into_error)?;

    let frame = frame.into_shared();
    *frames = Some(CachedRootFrame {
        prose: source.copy_prose()?,
        dimensions,
        minimum,
        frame: std::sync::Arc::clone(&frame),
    });
    Ok(frame)
}

#[cfg(test)]
#[test]
fn accepted_scene_holds_no_operation_fonts_or_analysis_during_publication() {
    let source = Plot::scatter(
        crate::NumericValues::new("x", [0.0, 1.0]),
        crate::NumericValues::new("y", [1.0, 0.0]),
    )
    .title("Independent frozen title")
    .size(640, 480)
    .erase();
    let mut probes = None;
    let plan = PlotPlan::new_with_theme_factory(
        &source,
        source.kind(),
        || Ok(Box::new(source.description().resolve_theme()?)),
        |prepared, replay| {
            let environment = prepared.text.prepared_font_environment().unwrap();
            let core = environment.liveness_probe();
            let operation = environment.operation().unwrap().liveness_probe();
            let caches = prepared.caches.borrow();
            let (_, title) = caches
                .frames
                .as_ref()
                .unwrap()
                .frame
                .root_text
                .placed_text()
                .next()
                .unwrap();
            let analysis = title.analysis_liveness_probe();
            assert!(core() && operation() && analysis());
            assert!(replay
                .retained_text()
                .iter()
                .any(|(_, text)| text.shares_content(title)));
            probes = Some((core, operation, analysis));
        },
    )
    .unwrap();
    let (core, operation, analysis) = probes.unwrap();
    assert!(!core() && !operation() && !analysis());
    drop(source);
    let mut backend = plan.take_svg_backend().unwrap();
    plan.render(&mut backend).unwrap();
    let scene = crate::scene::RenderedScene::new(
        crate::layout::RootSize::new(640, 480),
        backend.into_output(),
    )
    .unwrap();
    drop(plan);
    let outline = scene.svg_with_text_as_paths().unwrap();
    assert!(!std::str::from_utf8(&outline).unwrap().contains("<text"));
    assert!(scene
        .png_bytes(&crate::output::PngOptions::default())
        .is_ok());
    assert!(!core() && !operation() && !analysis());
}

#[cfg(test)]
pub(super) struct PlotPlan {
    root: crate::layout::FrozenRoot<TextReplayPlan>,
}

#[cfg(test)]
impl PlotPlan {
    fn new_with_theme_factory(
        source: &Plot,
        _kind: PlotKind,
        resolve_theme: impl FnOnce() -> Result<Box<ResolvedTheme>, Error>,
        inspect: impl FnOnce(&Root<'_>, &TextReplayPlan),
    ) -> Result<Self, Error> {
        let sizing = source.description().sizing_request();
        let root = crate::layout::plan_root(
            sizing,
            |prepared_stage| {
                prepare_plot_root_with_theme(
                    source.description(),
                    *resolve_theme()?,
                    prepared_stage,
                )
            },
            Root::measure,
            |prepared, assigned, layout, final_stage| {
                assigned.dimensions()?;
                #[cfg(test)]
                let fonts = crate::font::canonical::planning_counts();
                let verifier = prepared.sealed_verifier()?;
                let replay = capture_selected(prepared, layout, &verifier, final_stage)?;
                #[cfg(test)]
                assert_eq!(
                    crate::font::canonical::planning_counts(),
                    fonts,
                    "Plot capture must not discover, resolve, probe, admit, seal or shape fonts"
                );
                #[cfg(test)]
                inspect(prepared, &replay);
                Ok(replay)
            },
        )?;
        let (width, height) = root.size().layout_dimensions()?;
        validate_text_replay_plan(width, height, root.plan(), "prepared plot Null replay")?;
        Ok(Self { root })
    }

    pub(super) fn render(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        #[cfg(test)]
        super::FINAL_PLOT_RENDER_CALLS.with(|calls| calls.set(calls.get() + 1));
        let (width, height) = self.dimensions();
        self.root
            .plan()
            .replay(width, height, backend, "prepared plot scene replay")
    }

    pub(super) fn dimensions(&self) -> (f64, f64) {
        self.root
            .size()
            .layout_dimensions()
            .expect("validated root size")
    }

    pub(super) fn take_svg_backend(&self) -> Result<crate::render::svg_backend::SvgBackend, Error> {
        self.root.plan().take_svg_backend()
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "standalone scene rendering keeps root occurrence, frozen placement and pick contexts, measured layout and backend explicit"
)]
fn render_plot_scene(
    root: &Root<'_>,
    source: &PlotDescription,
    kind: PlotKind,
    width: f64,
    height: f64,
    layout: &MeasuredOwnedPlan,
    placement_context: &crate::canvas::CanvasPlacementContext<'_>,
    backend: &mut dyn Backend,
    picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
) -> Result<(), Error> {
    crate::decorations::apply::root_surface(
        backend,
        PixelRect::new(0.0, width, 0.0, height),
        layout.root_paint,
    )?;
    match &layout.content {
        MeasuredRootContent::Table(table) => table.paint(backend),
        MeasuredRootContent::Single { plot, legend } => {
            render_single_plot_owned(
                source,
                kind,
                plot,
                &[],
                legend.as_ref(),
                &layout.frame,
                &PanelPath::root(),
                placement_context,
                backend,
                picking,
            )?;
            super::insets::render_parent_insets(
                root,
                layout,
                &plot.plot_id,
                plot.result.layout.projection.panel_box(),
                placement_context,
                backend,
                picking,
            )?;
            placement_context.defer_plot_connectors(
                root,
                &plot.plot_id,
                layout.frame.panel_box,
                backend,
            )
        }
        MeasuredRootContent::Facets(plan) => plan.render(
            source,
            &layout.frame,
            backend,
            &super::facets::FacetScene {
                root,
                measured: layout,
                placements: placement_context,
                picking,
            },
        ),
        MeasuredRootContent::Canvas(_) => unreachable!("standalone measured content"),
    }
}

fn measure_single_plot(
    root: &Root<'_>,
    registered: &PlotRegistration<'_>,
    measurement: RootAssignment,
    theme: &TextRequestContext<'_, '_>,
    canvas_layout: std::sync::Arc<crate::layout::RootFramePlan>,
    round: &mut crate::layout::kernel::FeedbackRound,
) -> Result<MeasuredOwnedPlan, Error> {
    let source = registered.source;
    let kind = source.kind();
    let intrinsic = root.plot_intrinsic(&registered.scope.id)?;
    let cell = canvas_layout.panel_box;
    source.configured_source_rows()?;
    theme.text.prepared_font_environment()?;
    let factory = root.plot_assignment_factory(&measurement, &registered.scope.id)?;
    let scope = crate::layout::fit::FitScope::root();
    let entry = factory.assign(
        PlotAllocationInputs {
            dimensions: PlotMeasureDimensions {
                canvas: measurement.measurement_size,
                output_override: None,
            },
            cell,
            frame: cell,
            body: cell,
            axis_label_width: cell.width(),
            // A viewport has no axis-driven height pass. Its selected size
            // must already be the page used for projections and picking.
            content_height: measurement.request.automatic_height()
                && !crate::plots::drawing::axisless(source),
            fill_content_height: false,
            content_preference: None,
            insets: ParentInsets::consumed(round, &registered.scope.address),
            guide: GuideTrialAssignment {
                edge: source.legend_position_spec(),
                compact: false,
                allocation: None,
            },
        },
        round,
        None,
    )?;
    super::validate_interior_preparation(registered)?;
    let discrete_guide = if registered.policy.discrete_guide_use
        != crate::decorations::legend::discrete::scoped::GuideUse::Local
        || kind == PlotKind::Matrix
    {
        None
    } else {
        super::registration::guide_descriptor(Some(registered))?
            .map(|descriptor| {
                crate::decorations::legend::discrete::GuideSlot::new(
                    descriptor,
                    &crate::layout::ComponentAddress::root()
                        .child(crate::layout::AddressRole::PlotBody, 0)?,
                    source.legend_position_spec(),
                )
            })
            .transpose()?
    };
    let guides = crate::decorations::legend::discrete::scoped::GuideConsumption {
        use_kind: super::registration::discrete_guide_use(source, Some(registered)),
        local_guide: discrete_guide.as_ref(),
        dependencies: &[],
    };
    let panel_plan = crate::layout::fit::measured(crate::decorations::plan::plan_plot(
        &factory,
        entry,
        crate::decorations::plan::LegendRole::Panel,
        guides,
        &scope,
        round,
    ))
    .map_err(crate::layout::fit::PlanError::into_error)?;

    complete_single(
        registered,
        measurement,
        canvas_layout,
        panel_plan,
        theme,
        intrinsic,
        &root.operation,
        round,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "standalone completion keeps selected geometry and its original intrinsic, operation and feedback owners explicit"
)]
pub(crate) fn complete_single(
    registered: &PlotRegistration<'_>,
    measurement: RootAssignment,
    mut canvas_layout: std::sync::Arc<crate::layout::RootFramePlan>,
    panel_plan: std::sync::Arc<MeasuredPlotPlan>,
    theme: &TextRequestContext<'_, '_>,
    intrinsic: &super::root::PlotIntrinsics,
    operation: &crate::font::canonical::OperationContext,
    round: &mut crate::layout::kernel::FeedbackRound,
) -> Result<MeasuredOwnedPlan, Error> {
    let source = registered.source;
    let kind = source.kind();
    let mut size = measurement.measurement_size;
    if panel_plan.selected.content_height {
        let height = crate::layout::kernel::root_dimension(
            canvas_layout.height_for_body(
                panel_plan
                    .preference
                    .as_ref()
                    .expect("content frame height preference")
                    .height,
                theme,
            )?,
        )?;
        size = crate::layout::RootSize::new(
            panel_plan.selected.dimensions.canvas_size().dimensions()?.0,
            height,
        );
        let mut resized = crate::builder::measure_root_frame(
            registered,
            size,
            crate::builder::RootFrameDomainInput::Selected(&panel_plan.selected),
            theme,
            intrinsic,
            operation,
            &crate::layout::fit::FitScope::root(),
        )
        .map_err(crate::layout::fit::PlanError::into_error)?;
        resized.panel_box = crate::orchestrator::assignment::completion_frame(
            kind,
            &panel_plan.selected,
            &panel_plan.result,
        );
        canvas_layout = resized.into_shared();
    }
    if panel_plan.result.axes.is_some() && !matches!(kind, PlotKind::Matrix | PlotKind::Marginal) {
        std::sync::Arc::make_mut(&mut canvas_layout)
            .root_text
            .center_on_axes(panel_plan.result.layout.projection.panel_box())?;
    }
    round.observe_canvas(&canvas_layout)?;
    let legend = panel_plan
        .legend
        .as_ref()
        .map(|resolved| {
            let draw = resolved.legend.select(resolved.bounds)?;
            let mut geometry = crate::render::geometry::GeometrySnapshot::new();
            draw.geometry(&mut geometry)?;
            geometry.observe_feedback(round)?;
            check_guide_bounds(
                &geometry,
                size,
                crate::decorations::legend::address_role(source.legend_position_spec()),
                round,
            )?;
            let mut layer = String::new();
            let length = super::registration::render_name(Some(registered))
                .map_or(Some(6), |scope| scope.len().checked_add(7))
                .ok_or_else(|| Error::Render("standalone legend layer length overflow".into()))?;
            crate::data::source::reserve_source_string(&mut layer, length)?;
            if let Some(scope) = super::registration::render_name(Some(registered)) {
                layer.push_str(scope);
                layer.push('-');
            }
            layer.push_str("legend");
            Ok::<_, Error>((layer, draw))
        })
        .transpose()?;
    // These guides are already measured as part of the marks. Validate their
    // ink against the completed page without reporting geometry a second time.
    if let Some(draw) = panel_plan
        .result
        .marks
        .as_ref()
        .and_then(|m| m.payload.legend_draw())
    {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        draw.geometry(&mut geometry)?;
        check_guide_bounds(
            &geometry,
            size,
            crate::layout::AddressRole::OutsideGuideRight,
            round,
        )?;
    }
    Ok(MeasuredOwnedPlan {
        measurement,
        size,
        frame: canvas_layout,
        root_paint: theme.surfaces.canvas_root,
        content: MeasuredRootContent::Single {
            plot: panel_plan,
            legend,
        },
        inset_levels: Vec::new(),
        inset_roots: crate::orchestrator::insets::InsetRootIndex::default(),
    })
}

fn check_guide_bounds(
    geometry: &crate::render::geometry::GeometrySnapshot,
    size: crate::layout::RootSize,
    role: crate::layout::AddressRole,
    round: &mut crate::layout::kernel::FeedbackRound,
) -> Result<(), Error> {
    let (width, height) = size.layout_dimensions()?;
    if geometry
        .bounds()
        .iter()
        .any(|ink| ink.left < 0.0 || ink.right > width || ink.bottom < 0.0 || ink.top > height)
    {
        let scope = crate::layout::fit::FitScope::root()
            .child(crate::layout::AddressRole::PlotBody, 0)?
            .child(role, 0)?;
        round.record_failure(scope.failure(
            crate::layout::fit::FitKind::LegendOrGuide,
            "selected guide ink exceeds the exact root",
        ))?;
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "owned single-plot rendering keeps prose owner, placement/frozen plot inputs, picking and backend explicit"
)]
pub(crate) fn render_single_plot_owned(
    source: &PlotDescription,
    kind: PlotKind,
    plot: &MeasuredPlotPlan,
    borrowed_rails: &[crate::canvas::plot_rail::PlotRailPlan],
    legend: Option<&(String, crate::decorations::legend::LegendDrawPlan)>,
    frame: &crate::layout::RootFramePlan,
    prose_owner: &PanelPath,
    placement_context: &crate::canvas::CanvasPlacementContext<'_>,
    backend: &mut dyn Backend,
    picking: Option<&std::sync::Mutex<crate::elements::picking::PickCollector>>,
) -> Result<(), Error> {
    crate::decorations::apply::panel_surface(plot, backend)?;
    if plot.result.decoration_mode == DecorationMode::Standard
        || !source.grid_lines_spec().is_empty()
    {
        crate::decorations::apply::apply_grid(
            &plot.layers.as_ref().expect("standalone plot layers").grid,
            plot,
            backend,
        )?;
    }
    source.configured_source_rows()?;
    crate::layout::interior::InteriorRoute::classify(kind).validate(source)?;
    let rendered = crate::decorations::apply::draw_body(plot, source, backend)?;

    match plot.result.decoration_mode {
        DecorationMode::Standard | DecorationMode::Axisless | DecorationMode::ChildAxes => {
            crate::decorations::apply::apply_axes(
                &plot.layers.as_ref().expect("standalone plot layers").axes,
                plot,
                Default::default(),
                backend,
            )?;
            if let Some((layer, legend)) = legend {
                with_paint(
                    backend,
                    &plot.panel_path,
                    PaintRole::Legend,
                    None,
                    |backend| {
                        crate::render::backend::with_layer(backend, layer, |backend| {
                            legend.draw(backend)
                        })
                    },
                )?;
            }
        }
        DecorationMode::SelfManaged => {}
    }
    let mut borrowed = borrowed_rails.iter();
    for rail in &plot.rails {
        rail.panel(&mut borrowed)?
            .paint(backend, &rail.owner, picking)?;
    }
    with_paint(
        backend,
        prose_owner,
        PaintRole::RootProse,
        None,
        |backend| frame.root_text.draw(source.prose(), backend),
    )?;
    placement_context.defer_plot(source, plot, backend)?;
    debug_assert_eq!(rendered, plot.result.decoration_mode);
    Ok(())
}

#[cfg(test)]
impl Plot {
    pub(crate) fn preflight_panel(
        &self,
        kind: PlotKind,
        panel: crate::layout::PixelRect,
        theme: &TextRequestContext<'_, '_>,
    ) -> Result<PlotRenderResult, Error> {
        with_prepared_plot_for_test(
            self,
            theme,
            |_| Ok(()),
            |source, root, request, _operation, round| {
                crate::layout::interior::InteriorRoute::classify(kind).validate(source)?;
                source.validate_category_order_configuration(kind)?;
                if !source.significance_annotations().is_empty()
                    && !kind.supports_significance_annotations()
                {
                    return Err(Error::Data(format!(
                        "significance annotations are not supported for {kind:?}; use a supported categorical family or remove the annotations"
                    ).into()));
                }
                source.configured_source_rows()?;
                request.text.prepared_font_environment()?;
                let measurement = root.assignment_factory().assign(
                    source
                        .sizing_request()
                        .assigned_size()
                        .unwrap_or(crate::layout::RootSize::new(1, 1)),
                );
                let registered = &root.plots[0];
                let factory = root.plot_assignment_factory(&measurement, &registered.scope.id)?;
                let entry = factory.assign(
                    super::assignment::PlotAllocationInputs::for_test(
                        measurement.measurement_size,
                        panel,
                        round,
                        &registered.scope.address,
                    ),
                    round,
                    None,
                )?;
                crate::layout::fit::measured(crate::layout::fit::outcome(
                    super::measure_probe(
                        &factory,
                        entry,
                        crate::decorations::legend::discrete::scoped::SUPPRESSED_GUIDES,
                        &crate::layout::fit::ROOT_SCOPE,
                    )
                    .map(|(_, result)| result),
                ))
                .map_err(crate::layout::fit::PlanError::into_error)
            },
        )?
    }
}

/// Train a direct declaration once, with its installed occurrence. The host
/// has no floating children and never contributes a second projection to the
/// enclosing Canvas. Paint the selected plan straight into the caller's batch.
pub(super) fn place_trained_panel(
    source: &PlotDescription,
    capture: &mut super::elements_draw::PanelCapture<'_>,
) -> crate::Result<super::elements_draw::StandaloneOutput> {
    RenderStack::NativeRoot.check()?;
    let src = RootSource::Plot(source);
    let owner = capture.owner.clone();
    let parent = capture.parent;
    let active = capture.active_panel;
    // Plot components share the real host path, unlike Canvas placements.
    // Isolate trial resets while keeping the same operation's pick owner IDs.
    let saved = if let Some(pick) = &parent.pick_collector {
        pick.lock()
            .map_err(|_| Error::Render("pick collector lock poisoned".into()))?
            .panels
            .remove(active)
    } else {
        None
    };
    let (frozen, _, _) = crate::layout::kernel::plan_root_with_options(
        src.request(),
        false,
        false,
        |stage| {
            let mut root = Root::prepare(src, stage)?;
            root.operation
                .pick_collector
                .clone_from(&parent.pick_collector);
            let scope = &mut root.plots[0].scope;
            scope.panel_prefix.clone_from(active);
            scope.occurrence.clone_from(&owner);
            Ok(root)
        },
        Root::measure,
        |root, size, plan, _| {
            let (width, height) = size.layout_dimensions()?;
            let (vw, vh) = size.dimensions()?;
            let verifier = root.sealed_verifier()?;
            let placements = crate::canvas::CanvasPlacementContext::new(
                None,
                &[],
                None,
                None,
                &root.floating_guides,
            );
            {
                let mut drawn = root
                    .operation
                    .drawn_collector
                    .lock()
                    .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?;
                drawn.placement_size = Some((width, height));
                if let MeasuredRootContent::Single { plot, .. } = &plan.content {
                    root.plot(&plot.plot_id)?.capture_color_scales(
                        &plot.panel_path,
                        None,
                        &mut drawn.color_scales,
                    )?;
                }
            }
            capture.complete(
                &root.operation,
                Some(&verifier),
                crate::layout::Rect::new(0., 0., vw, vh)?,
                (0., 0.),
                height,
                |backend| {
                    render_plot_scene(
                        root,
                        source,
                        source.kind(),
                        width,
                        height,
                        &plan,
                        &placements,
                        backend,
                        root.operation.pick_collector.as_deref(),
                    )
                },
            )
        },
    )?;
    if let Some(pick) = &parent.pick_collector {
        pick.lock()
            .map_err(|_| Error::Render("pick collector lock poisoned".into()))?
            .finish_placement(active, saved);
    }
    Ok(frozen.plan().clone())
}
