//! Render orchestration over stable descriptions and one root operation.

use crate::builder::Plot;
#[cfg(test)]
use crate::render::backend::Backend;
use crate::spec::{PlotKind, PlotMeasureContext, PlotRenderResult};
use crate::Error;

mod artifacts;
pub(crate) mod assignment;
mod backend;
pub(crate) mod coordinates_extras;
pub(crate) mod elements_draw;
pub(crate) mod facets;
pub(crate) mod insets;
pub(crate) mod paint_scales;
mod table;
pub(crate) use facets::{prepare_discrete_guide, prepare_facet_scopes};
pub(crate) mod layers;
mod lifecycle;
#[cfg(test)]
pub(crate) use lifecycle::{complete_prepared_plot_for_test, with_prepared_plot_for_test};
mod output;
pub(crate) mod plan;
pub(crate) mod registration;
pub(crate) mod root;
pub(crate) mod science;
pub(crate) mod scientific_overlay;
pub(crate) mod shared_ticks;
mod validation;

pub(crate) use artifacts::{publication_destination, write_atomic};
pub(crate) use backend::{capture_calls, validate_text_replay_plan, TextReplayPlan};
pub(crate) use facets::text_census_labels as facet_text_census_labels;
pub(crate) use lifecycle::{
    capture_selected, freeze_frame, layout_report, plan_scene, render_scene,
    render_scene_for_picking, render_scene_with_builds, render_scene_with_results, RegisteredRoot,
    RenderStack,
};

#[cfg(test)]
thread_local! {
    pub(crate) static SELECTED_INTERIOR_MEASUREMENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static FINAL_PLOT_RENDER_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Validate the complete selected chart without publishing an output.
    ///
    /// # Errors
    ///
    /// Returns an error when preparation, measurement or validating replay fails.
    pub fn preflight(&self) -> Result<(), Error> {
        self.preflight_with_operation(&crate::operation::OperationOptions::default())
    }

    /// Preflight using the cancellation options of this call.
    pub fn preflight_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> Result<(), Error> {
        crate::operation::run(options, || {
            plan_scene(root::RootSource::Plot(self.description())).map(drop)
        })
    }

    #[cfg(test)]
    pub(crate) fn render_with_backend(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        let frozen = plan_scene(root::RootSource::Plot(self.description()))?;
        let (width, height) = frozen.size().layout_dimensions()?;
        FINAL_PLOT_RENDER_CALLS.with(|calls| calls.set(calls.get() + 1));
        frozen
            .plan()
            .replay(width, height, backend, "prepared plot scene replay")
    }

    #[cfg(test)]
    pub(crate) fn render_kind(
        &self,
        kind: PlotKind,
        backend: &mut dyn Backend,
    ) -> Result<(), Error> {
        self.description().validate_configuration(kind)?;
        self.render_with_backend(backend)
    }
}

pub(crate) fn validate_interior_preparation(
    registered: &registration::PlotRegistration<'_>,
) -> Result<(), Error> {
    if crate::layout::interior::InteriorRoute::classify(registered.source.kind()).is_coordinate()
        && registered.axes.coordinate().is_none()
    {
        return Err(Error::Render(
            "native coordinate panel requires root-prepared axes".into(),
        ));
    }
    Ok(())
}

pub(crate) fn measure_plot(
    factory: &assignment::PlotMeasureAssignmentFactory<'_, '_>,
    entry: assignment::PlotMeasureAssignment,
    guides: crate::decorations::legend::discrete::scoped::GuideConsumption<'_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<(assignment::PlotMeasureAssignment, PlotRenderResult), crate::layout::fit::PlanError> {
    let request =
        crate::text::TextRequestContext::new(&factory.registered.appearance, factory.text);
    measure_plot_with_request(factory, entry, guides, scope, &request)
}

pub(crate) fn measure_probe(
    factory: &assignment::PlotMeasureAssignmentFactory<'_, '_>,
    entry: assignment::PlotMeasureAssignment,
    guides: crate::decorations::legend::discrete::scoped::GuideConsumption<'_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<(assignment::PlotMeasureAssignment, PlotRenderResult), crate::layout::fit::PlanError> {
    let source = factory.registered.source;
    crate::layout::interior::InteriorRoute::classify(source.kind()).validate(source)?;
    let appearance = factory.registered.appearance.clone();
    let request = crate::text::TextRequestContext::new(&appearance, factory.text);
    let mut frame = crate::layout::Layout::envelope(entry.body);
    let request = if factory.registered.axes.coordinate().is_some() {
        let context = factory.context(&entry, guides, scope)?;
        let ranges = [
            context.axis_range(crate::layout::AxisSide::Bottom)?,
            context.axis_range(crate::layout::AxisSide::Left)?,
        ];
        frame.projection = crate::layout::interior::coordinate::projection_for_panel(
            factory.registered,
            entry.body,
            ranges,
            [None, None],
        )?;
        request.with_text_projection(factory.registered, &frame, entry.dimensions)
    } else {
        request
    };
    let guides = if factory.canvas.is_some() {
        // Canvas probes resolve the same-level routed guide use before measuring.
        guides
    } else {
        crate::decorations::legend::discrete::scoped::GuideConsumption {
            use_kind: registration::discrete_guide_use(source, Some(factory.registered)),
            ..guides
        }
    };
    measure_plot_with_request(factory, entry, guides, scope, &request)
}

fn measure_plot_with_request(
    factory: &assignment::PlotMeasureAssignmentFactory<'_, '_>,
    entry: assignment::PlotMeasureAssignment,
    guides: crate::decorations::legend::discrete::scoped::GuideConsumption<'_>,
    scope: &crate::layout::fit::FitScope,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(assignment::PlotMeasureAssignment, PlotRenderResult), crate::layout::fit::PlanError> {
    validate_interior_preparation(factory.registered)?;
    #[cfg(test)]
    SELECTED_INTERIOR_MEASUREMENTS.with(|calls| calls.set(calls.get() + 1));
    let (entry, explanation) =
        crate::numeric::values::reserve(factory, entry, guides, request, scope)?;
    let result = {
        let context = factory.context(&entry, guides, scope)?;
        let result = crate::layout::interior::measure(&context, request)?;
        finish_selected_interior(&context, result, explanation, request)?
    };
    Ok((entry, result))
}

/// Finish the original selected-interior tail after the scientific producer.
/// The caller supplies its already selected request and explanation, never a
/// second measurement or a reconstructed context.
#[expect(
    clippy::too_many_lines,
    reason = "freezes panel significance, guides, coordinate extras, and text annotations together"
)]
fn finish_selected_interior(
    context: &PlotMeasureContext<'_, '_>,
    mut result: PlotRenderResult,
    explanation: Option<crate::numeric::values::ValueExplanation>,
    request: &crate::text::TextRequestContext<'_, '_>,
) -> Result<PlotRenderResult, crate::layout::fit::PlanError> {
    let source = context.registered.source;
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    if let Some(crate::numeric::values::ValueExplanation::Placed(explanation)) = &explanation {
        geometry.text(explanation.placement, &explanation.plan, None)?;
    }
    if matches!(
        source.kind(),
        PlotKind::Boxplot
            | PlotKind::Boxenplot
            | PlotKind::Violin
            | PlotKind::Ridgeline
            | PlotKind::Raincloud
    ) {
        if let Some(significance) = result.significance.as_ref().filter(|p| !p.is_outside()) {
            for bracket in &significance.brackets {
                geometry.bracket(crate::render::backend::PlannedSignificanceCall {
                    capture: None,
                    bracket: &bracket.geometry,
                    style: &bracket.style,
                    label: &bracket.label,
                })?;
            }
        }
    }
    let (root_w, root_h) = context
        .assignment
        .local
        .dimensions
        .canvas_size()
        .layout_dimensions()?;
    let panel_path = context.registered.scope.panel_path();
    let orig_facet = context
        .registered
        .scope
        .numeric_owner
        .original_facet
        .as_ref();
    if let Some(axes) = &mut result.axes {
        axes.component_visible = [0, 1].map(|side| context.registered.component_axis_visible(side));
        axes.register_context_owners(context.operation, &panel_path)?;
    }
    let shared_secondary = &context.assignment.local.shared_secondary_ranges;
    let extras = coordinates_extras::CoordinateExtrasSnapshot::measure(
        source,
        context.registered,
        &mut result,
        context.assignment.local.dimensions,
        context.assignment.local.body,
        crate::layout::PixelRect::new(0.0, root_w, 0.0, root_h),
        &context.registered.appearance,
        request,
        context.fit_scope,
        context.registered.axis_numeric_binding(context.operation)?,
        shared_secondary,
        orig_facet,
        &context.registered.scope.local_panel_path(),
        &mut geometry,
    )?
    .map(crate::data::source::source_arc)
    .transpose()?;
    if let (Some(plan), Some(axes)) = (&mut result.significance, &mut result.axes) {
        plan.install_outside(axes, &result.layout.projection, context.fit_scope())?;
    }
    if let Some(grids) = context
        .registered
        .policy
        .grid_lines
        .as_deref()
        .filter(|grids| !grids.deferred && !grids.sources.is_empty())
    {
        let axes = result.axes.as_ref().ok_or_else(|| {
            Error::Render("standalone Plot gridlines require measured axes".into())
        })?;
        let extra_grid = crate::layout::panel::build_plot_grid_lines(
            source.grid_lines_spec(),
            |index| source.grid_line_input(index),
            &grids.sources,
            axes,
            |_| Some(&result),
            request,
            || context.registered.axis_numeric_binding(context.operation),
            context.fit_scope(),
        )?;
        if let Some(axes) = &mut result.axes {
            axes.set_extra_grid(extra_grid);
        }
    }
    let ref_ctx = context.registered.scope.occurrence.clone();
    let mut host_cat_vecs: [Option<Vec<(crate::data::RawKey, f64)>>; 2] = [None, None];
    let mut host_temporal: [Option<&crate::coordinates::time::PreparedTemporalAxis>; 2] =
        [None, None];
    if let Some(axes_owner) = context.registered.axes.coordinate() {
        let srcs = axes_owner.sources();
        for side in 0..2 {
            host_temporal[side] = srcs[side].temporal.as_ref();
            if let Some(cats) = &srcs[side].categories {
                let measured_ticks = if side == 0 {
                    &result.layout.x_axis.ticks
                } else {
                    &result.layout.y_axis.ticks
                };
                if context.registered.policy.borrowed_axes[side]
                    && context.operation.pick_collector.is_some()
                    && !measured_ticks.is_empty()
                {
                    let keys =
                        crate::data::source::collect_source(cats.keys.iter().cloned().map(Ok))?;
                    let captures = result.borrowed_axes.get_or_insert_with(Default::default);
                    captures[side]
                        .get_or_insert_with(Default::default)
                        .category_keys = Some(keys);
                }
                let pairs = if measured_ticks.len() == cats.raw.len() {
                    cats.keys
                        .iter()
                        .cloned()
                        .zip(measured_ticks.iter().map(|tick| tick.position))
                        .collect()
                } else {
                    cats.keys
                        .iter()
                        .cloned()
                        .zip(cats.ticks.iter().map(|tick| tick.position))
                        .collect()
                };
                host_cat_vecs[side] = Some(pairs);
            }
        }
    }
    if let Some(pick_arc) = &context.operation.pick_collector {
        if let Ok(mut guard) = pick_arc.lock() {
            if let Some(crate::layout::interior::MarkPayload::Matrix(matrix)) =
                result.marks.as_ref().map(|marks| &marks.payload)
            {
                // The outer envelope is not a data projection. Start each
                // occupied cell with its own pick order.
                for (x, y, _) in matrix.region_projections() {
                    guard.reset_panel_primary(
                        &panel_path.clone().matrix(x.clone(), y.clone()),
                        source.layer_draw_order_spec().to_vec(),
                    );
                }
            } else {
                guard.set_panel_order(&panel_path, source.layer_draw_order_spec().to_vec());
            }
        }
    }
    // Fit and visibility used facet-local indices. The winning declaration
    // uses the original annotation slot, even after shelf sorting.
    if let Some(plan) = &mut result.significance {
        for index in &mut plan.hidden {
            *index = context.registered.policy.significance_indices[*index];
        }
        for bracket in &mut plan.brackets {
            bracket.source_index =
                context.registered.policy.significance_indices[bracket.source_index];
        }
    }
    result.primary_context = Some(crate::elements::primary_emit::PrimaryRenderContext {
        root_id: ref_ctx.root.clone(),
        ancestors: ref_ctx.ancestors.clone(),
        placement_id: ref_ctx.placement.clone(),
        declaring_panel: ref_ctx.declaring_panel.clone(),
        panel_path: panel_path.clone(),
        source_facet: context.registered.scope.source_facet_path(source),
        local_facet: orig_facet.map(|_| context.registered.scope.local_panel_path()),
        root_size: (root_w, root_h),
        projection: result.layout.projection.clone(),
        pick_collector: context.operation.pick_collector.clone(),
        drawn_collector: context.operation.drawn_collector.clone(),
        mount: crate::elements::LayerSlot::Primary.into(),
        direct_element: false,
        layer_identity: ref_ctx.placement.clone(),
        layer_name: None,
        layer_axis: None,
        clip_override: None,
    });
    let host_categories = [host_cat_vecs[0].as_deref(), host_cat_vecs[1].as_deref()];
    let mut notes =
        elements_draw::panel_annotation::Batch::new(context.registered, &result, (root_w, root_h))?;
    let authored = if !source.added_layers_spec().is_empty()
        && matches!(source.kind(), PlotKind::Marginal | PlotKind::Matrix)
    {
        let mut combined_before = Vec::new();
        let mut combined_after = Vec::new();
        let sub_panels: Vec<(crate::layout::PanelPath, crate::layout::Projection)> =
            match result.marks.as_deref().map(|m| &m.payload) {
                Some(crate::layout::interior::MarkPayload::Marginal(mp)) => mp
                    .region_projections()
                    .map(|(reg, proj)| (panel_path.clone().marginal(reg), proj.clone()))
                    .collect(),
                Some(crate::layout::interior::MarkPayload::Matrix(mp)) => mp
                    .region_projections()
                    .map(|(xk, yk, proj)| {
                        (
                            panel_path.clone().matrix(xk.clone(), yk.clone()),
                            proj.clone(),
                        )
                    })
                    .collect(),
                _ => Vec::new(),
            };
        for (sub_path, sub_proj) in sub_panels {
            let mut sub_layout = crate::layout::Layout::envelope(sub_proj.panel_box());
            sub_layout.projection = sub_proj;
            let sub_request = request.with_text_projection(
                context.registered,
                &sub_layout,
                context.assignment.local.dimensions,
            );
            if let Some(part) = elements_draw::AuthoredElementsSnapshot::measure(
                &mut notes,
                source,
                Some(context),
                &sub_layout.projection,
                None,
                (root_w, root_h),
                &context.registered.appearance,
                &sub_request,
                context.fit_scope,
                context
                    .registered
                    .scope
                    .numeric_owner
                    .original_facet
                    .as_ref(),
                Some(context.operation),
                Some(crate::elements::ElementScope {
                    root: &ref_ctx.root,
                    ancestors: &ref_ctx.ancestors,
                    placement: &ref_ctx.placement,
                    declaring_panel: &ref_ctx.declaring_panel,
                    active_panel: &sub_path,
                }),
                shared_secondary,
                [None, None],
                [None, None],
                &mut geometry,
            )? {
                combined_before.extend(part.before_primary);
                combined_after.extend(part.after_primary);
            }
        }
        if combined_before.is_empty() && combined_after.is_empty() {
            None
        } else {
            Some(crate::data::source::source_arc(
                elements_draw::AuthoredElementsSnapshot {
                    primary_gaps: None,
                    before_primary: combined_before,
                    after_primary: combined_after,
                },
            )?)
        }
    } else {
        // Authored data directions need the selected axes, even when the
        // request entered through a probe with a provisional projection.
        let panel_request = request.with_text_projection(
            context.registered,
            &result.layout,
            context.assignment.local.dimensions,
        );
        elements_draw::AuthoredElementsSnapshot::measure(
            &mut notes,
            source,
            Some(context),
            &result.layout.projection,
            match result.marks.as_deref().map(|m| &m.payload) {
                Some(crate::layout::interior::MarkPayload::Line(line)) => Some(line),
                _ => None,
            },
            (root_w, root_h),
            &context.registered.appearance,
            &panel_request,
            context.fit_scope,
            context
                .registered
                .scope
                .numeric_owner
                .original_facet
                .as_ref(),
            Some(context.operation),
            Some(crate::elements::ElementScope {
                root: &ref_ctx.root,
                ancestors: &ref_ctx.ancestors,
                placement: &ref_ctx.placement,
                declaring_panel: &ref_ctx.declaring_panel,
                active_panel: &panel_path,
            }),
            shared_secondary,
            host_categories,
            host_temporal,
            &mut geometry,
        )?
        .map(crate::data::source::source_arc)
        .transpose()?
    };
    validate_frozen_axes_and_guides(Some(context.registered), &mut result)?;
    let panel_clip = if notes.figure_clip {
        let (width, height) = context
            .assignment
            .local
            .dimensions
            .figure_size()
            .dimensions()?;
        crate::layout::PixelRect::new(0.0, width, 0.0, height)
    } else {
        result.layout.projection.panel_box()
    };
    let canonical_clip = crate::render::backend::validate_clip_region(panel_clip)?.panel();
    let auto_tag = if let Some(tag) = &context.registered.policy.auto_tag {
        let selected = request.with_text_projection(
            context.registered,
            &result.layout,
            context.assignment.local.dimensions,
        );
        let tag = crate::decorations::panel_text::measure(tag, &selected, context.fit_scope)?;
        geometry.text(tag.placement, &tag.text_plan, Some(canonical_clip))?;
        let paint = Box::new(tag.retained_placement());
        crate::layout::fit::reserve_growth(&mut result.panel_text, 1, "automatic panel tag")?;
        result.panel_text.push(tag);
        Some(paint)
    } else {
        None
    };
    let text = notes.finish(
        &mut result.panel_text,
        context.fit_scope,
        canonical_clip,
        &mut geometry,
    )?;
    let panel_layer = if text.is_empty() {
        None
    } else {
        let mut name = String::new();
        let length = context
            .registered
            .scope
            .render_name
            .as_ref()
            .map_or(Some(10), |scope| scope.len().checked_add(11))
            .ok_or_else(|| Error::Render("panel text layer name overflow".into()))?;
        crate::data::source::reserve_source_string(&mut name, length)?;
        if let Some(scope) = &context.registered.scope.render_name {
            name.push_str(scope);
            name.push('-');
        }
        name.push_str("panel-text");
        Some(name)
    };
    result.annotations = Some(crate::data::source::source_arc(
        crate::layout::interior::SelectedAnnotationPlan {
            extras,
            authored,
            panel_layer,
            auto_tag,
            panel_clip,
            text,
            geometry,
            explanation,
        },
    )?);
    Ok(result)
}

fn validate_frozen_axes_and_guides(
    registered: Option<&registration::PlotRegistration<'_>>,
    result: &mut PlotRenderResult,
) -> Result<(), crate::layout::fit::PlanError> {
    if result.decoration_mode == crate::spec::DecorationMode::Standard && result.axes.is_none() {
        return Err(Error::Render("native panel is missing its frozen axes".into()).into());
    }
    if result.discrete_guide != registration::guide_descriptor(registered)? {
        return Err(
            Error::Render("selected producer changed its prepared discrete guide".into()).into(),
        );
    }
    Ok(())
}

#[cfg(test)]
fn validate_axis_text(
    layout: &crate::layout::Layout,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &crate::layout::fit::FitScope,
) -> Result<(), crate::layout::fit::PlanError> {
    layout
        .measure_axes(theme, scope, layout.test_semantics())
        .map(|_| ())
}

#[cfg(test)]
#[test]
fn later_axis_font_failure_wins_over_an_earlier_text_fit() {
    use crate::font::canonical::{test_sans_stack, PreparedFontEnvironment};
    use crate::layout::fit::{FitScope, PlanError};
    let theme = crate::Theme::publication()
        .customize()
        .font_stack(test_sans_stack().clone())
        .unwrap()
        .build()
        .unwrap()
        .resolve()
        .unwrap();
    let text = crate::text::TextService::default();
    text.fonts
        .set(PreparedFontEnvironment::synthetic())
        .unwrap();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    let mut layout =
        crate::layout::Layout::envelope(crate::layout::PixelRect::new(80.0, 610.0, 60.0, 450.0));
    layout.x_axis.label = Some("A".repeat(200).into());
    let scope = FitScope::root();
    assert!(matches!(
        validate_axis_text(&layout, &theme, &scope),
        Err(PlanError::Fit(_))
    ));
    layout.y_axis.label = Some("B".into());
    assert!(matches!(
        validate_axis_text(&layout, &theme, &scope),
        Err(PlanError::Fatal(error)) if error.to_string().contains("U+0042")
    ));
}

#[cfg(test)]
#[path = "orchestrator/tests.rs"]
mod tests;
