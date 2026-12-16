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
mod facets;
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
mod validation;

pub(crate) use artifacts::write_atomic;
pub(crate) use backend::{capture_calls, validate_text_replay_plan, TextReplayPlan};
pub(crate) use facets::text_census_labels as facet_text_census_labels;
pub(crate) use lifecycle::{
    capture_selected, check_recursive_render_stack, layout_report, paint_plot_floating_components,
    plan_scene, render_scene, render_scene_for_picking, render_scene_with_builds,
    render_scene_with_results,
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
    let mut frame = crate::layout::Layout::envelope(entry.body);
    {
        let context = factory.context(&entry, guides, scope)?;
        let [x, y] = if matches!(
            entry.domains,
            assignment::AxisDomainAssignments::Matrix { .. }
        ) {
            [(0.0, 1.0); 2]
        } else {
            [
                context.axis_range(crate::layout::AxisSide::Bottom)?,
                context.axis_range(crate::layout::AxisSide::Left)?,
            ]
        };
        let panel_path_pre = factory.registered.scope.panel_path();
        let orig_facet_pre = factory
            .registered
            .scope
            .numeric_owner
            .original_facet
            .as_ref();
        let (eff_x, _, _, _) =
            source.effective_primary_axis_spec(0, orig_facet_pre, &panel_path_pre);
        let (eff_y, _, _, _) =
            source.effective_primary_axis_spec(1, orig_facet_pre, &panel_path_pre);
        let is_forest_log10 = source.kind() == crate::plots::PlotKind::Forest
            && source.axis_scale_spec() == crate::coordinates::AxisScale::Log10;
        let x_scale = if is_forest_log10 {
            crate::coordinates::AxisScale::Linear
        } else {
            eff_x.scale
        };
        let y_scale = eff_y.scale;
        frame.projection = crate::layout::Projection::new(
            x,
            y,
            coordinates_extras::inset_panel_box_for_panel(
                entry.body.as_tuple(),
                factory.registered,
            ),
        )
        .with_axis_transforms(
            x_scale,
            y_scale,
            eff_x.reversed,
            eff_y.reversed,
            eff_x.breaks,
            eff_y.breaks,
            source.aspect_spec(),
        )?
        .with_coordinates(source.coordinates_spec())?;
    }
    let appearance = factory.registered.appearance.clone();
    let request = crate::text::TextRequestContext::new(&appearance, factory.text);
    let request = request.with_text_projection(factory.registered, &frame, entry.dimensions);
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
        PlotKind::Boxplot | PlotKind::Violin | PlotKind::Raincloud
    ) {
        if let Some(significance) = &result.significance {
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
    let guides = layers::GuideSnapshot::measure(
        source,
        &result,
        &context.registered.appearance,
        &mut geometry,
        orig_facet,
        root_h,
    )?;
    if let Some(axes) = &mut result.axes {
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
        &panel_path,
        &mut geometry,
    )?
    .map(crate::data::source::source_arc)
    .transpose()?;
    if !source.grid_lines_spec().is_empty() && !context.registered.policy.defer_grid_lines {
        let resolved =
            crate::data::source::collect_source(source.grid_lines_spec().iter().map(|grid| {
                Ok(match grid.get_axis().borrowed_ref() {
                    None => crate::orchestrator::root::PreparedGridLineSource::Standalone,
                    Some(reference) => match &reference.axis {
                        crate::coordinates::AxisRef::X => {
                            crate::orchestrator::root::PreparedGridLineSource::SelfAxis { side: 0 }
                        }
                        crate::coordinates::AxisRef::Y => {
                            crate::orchestrator::root::PreparedGridLineSource::SelfAxis { side: 1 }
                        }
                        crate::coordinates::AxisRef::Secondary { side, .. } => {
                            crate::orchestrator::root::PreparedGridLineSource::CanvasPlot {
                                source_slot: 0,
                                side: usize::from(!side.is_horizontal()),
                            }
                        }
                        crate::coordinates::AxisRef::Floating(_) => {
                            return Err(Error::Render(
                                "floating GridLines axes are not supported on standalone Plots"
                                    .into(),
                            ));
                        }
                    },
                })
            }))?;
        let axes = result.axes.as_ref().ok_or_else(|| {
            Error::Render("standalone Plot gridlines require measured axes".into())
        })?;
        let extra_grid = crate::layout::panel::build_plot_grid_lines(
            source.grid_lines_spec(),
            |index| source.grid_line_breaks(index),
            &resolved,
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
    let ref_ctx = context
        .canvas
        .and_then(|_| crate::Canvas::panel_ref_context_for(&context.registered.scope))
        .unwrap_or_else(|| {
            (
                source.identity.clone(),
                crate::elements::AncestorChain::EMPTY,
                source.identity.clone(),
                crate::layout::PanelPath::root(),
            )
        });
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
            guard.ensure_panel_projection(
                &panel_path,
                result.layout.projection.clone(),
                root_h,
                source.layer_draw_order_spec().to_vec(),
            );
        }
    }
    // Fit and visibility used facet-local indices. The winning declaration
    // uses the original annotation slot, even after shelf sorting.
    if let Some(plan) = &mut result.significance {
        for bracket in &mut plan.brackets {
            bracket.source_index =
                context.registered.policy.significance_indices[bracket.source_index];
        }
    }
    result.primary_context = Some(crate::elements::primary_emit::PrimaryRenderContext {
        root_id: ref_ctx.0.clone(),
        ancestors: ref_ctx.1.clone(),
        placement_id: ref_ctx.2.clone(),
        declaring_panel: ref_ctx.3.clone(),
        panel_path: panel_path.clone(),
        is_facet_panel: context
            .registered
            .scope
            .numeric_owner
            .original_facet
            .is_some(),
        root_size: (root_w, root_h),
        projection: result.layout.projection.clone(),
        pick_collector: context.operation.pick_collector.clone(),
        drawn_collector: context.operation.drawn_collector.clone(),
        layer_slot: crate::elements::LayerSlot::Primary,
        layer_identity: ref_ctx.2.clone(),
        layer_name: None,
        layer_axis: None,
        clip_override: None,
    });
    let host_categories = [host_cat_vecs[0].as_deref(), host_cat_vecs[1].as_deref()];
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
                Some(elements_draw::PickRefContext {
                    root: &ref_ctx.0,
                    ancestors: &ref_ctx.1,
                    placement: &ref_ctx.2,
                    declaring_panel: &ref_ctx.3,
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
            Some(elements_draw::PickRefContext {
                root: &ref_ctx.0,
                ancestors: &ref_ctx.1,
                placement: &ref_ctx.2,
                declaring_panel: &ref_ctx.3,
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
    result.panel_text = crate::decorations::panel_text::measure_plans(
        context.registered,
        context.assignment.local.dimensions,
        &result.layout,
        request,
        context.fit_scope,
    )?;
    let panel_clip = if source.panel_text_annotations().iter().any(|annotation| {
        annotation.position().as_corner().is_none()
            || annotation.content().get_layout().is_some_and(|layout| {
                layout
                    .instructions()
                    .overflow
                    .as_ref()
                    .is_some_and(|overflow| overflow.failure == crate::text::TextFailure::Visible)
            })
    }) {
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
    let text = crate::data::source::collect_source(result.panel_text.iter().map(|plan| {
        let placed = plan.retained_placement();
        geometry.text(placed.placement, &placed.plan, Some(canonical_clip))?;
        Ok(placed)
    }))?;
    let panel_layer = if source.panel_text_annotations().is_empty() {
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
            guides,
            extras,
            authored,
            panel_layer,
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
    if result.decoration_mode != crate::spec::DecorationMode::SelfManaged && result.axes.is_none() {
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
    use crate::layout::fit::{FitScope, PlanError};
    let theme = crate::Theme::publication().resolve().unwrap();
    let text = crate::text::TextService::default();
    let theme = crate::text::TextRequestContext::new(&theme, &text);
    theme.text.prepare_font_environment().unwrap();
    let mut layout =
        crate::layout::Layout::envelope(crate::layout::PixelRect::new(80.0, 610.0, 60.0, 450.0));
    layout.x_axis.label = Some("W".repeat(200).into());
    let scope = FitScope::root();
    assert!(matches!(
        validate_axis_text(&layout, &theme, &scope),
        Err(PlanError::Fit(_))
    ));
    layout.y_axis.label = Some("\u{10ffff}".into());
    assert!(matches!(
        validate_axis_text(&layout, &theme, &scope),
        Err(PlanError::Fatal(_))
    ));
}

#[cfg(test)]
#[path = "orchestrator/tests.rs"]
mod tests;
