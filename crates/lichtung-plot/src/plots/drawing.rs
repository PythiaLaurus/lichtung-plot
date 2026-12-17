//! Blank authorable 2D drawing area (`Plot<kind::Drawing>` / `Drawing`, `01`).
//!
//! When no axes are declared via `.axes(...)`, a `Drawing` produces zero axis
//! spines, ticks, gridlines, or axis gutters and never fabricates `[0, 1]`
//! placeholder observations. Requesting visible `X` or `Y` axes without either
//! explicit limits/categories or trainable data fails naming the missing axis.

use crate::builder::PlotDescription;
use crate::coordinates::{AxisRef, AxisScale};
use crate::layout::fit::PlanError;
use crate::layout::interior::SelectedMarkPlan;
use crate::layout::{Layout, PixelRect};
use crate::render::backend::Backend;
use crate::spec::{AxisDomain, DecorationMode, PlotMeasureContext, PlotRenderResult};
use crate::text::TextRequestContext;
use crate::{Error, Result};

use crate::plots::shared_x::prepared::{
    push_authored_axis_categories, push_prepared_overlay_categories, CategoryEntry,
};

/// Prepared metadata for a `Drawing` owner.
#[derive(Debug, Clone)]
pub(crate) struct PreparedDrawing {
    pub(crate) x_range: Option<(f64, f64)>,
    pub(crate) y_range: Option<(f64, f64)>,
    pub(crate) x_categories: Option<Vec<CategoryEntry>>,
    pub(crate) y_categories: Option<Vec<CategoryEntry>>,
}

/// Empty primary mark payload (all authored content is carried in `Added` layers).
#[derive(Debug, Clone, Default)]
pub(crate) struct DrawingPayload;

impl DrawingPayload {
    #[allow(
        clippy::unused_self,
        clippy::unnecessary_wraps,
        reason = "uniform MarkPayload::draw signature across plot families"
    )]
    pub(crate) fn draw(&self, _backend: &mut dyn Backend) -> Result<()> {
        Ok(())
    }
}

/// Check implicit placement dependencies without preparing layers or invoking
/// callbacks. Visible primary axes require domains at admission; hidden axes
/// can still acquire them from windows and data-bearing authored layers.
pub(crate) fn declares_projection(
    source: &PlotDescription,
    path: &crate::layout::PanelPath,
) -> Result<bool> {
    let mut present = [false; 2];
    for (side, axis) in [AxisRef::X, AxisRef::Y].iter().enumerate() {
        let (spec, ..) = source.effective_primary_axis_spec(side, None, path);
        present[side] = source.drawing_axes_spec().contains(axis)
            || spec.window.is_some()
            || spec.temporal_window.is_some();
    }
    for entry in source.added_layers_spec() {
        if present == [true, true] {
            break;
        }
        if entry.as_scientific().is_some_and(|sci| sci.visible) {
            return Ok(true);
        }
        if let crate::builder::AddedLayerContent::Authored(layer) = &entry.content {
            let (mut x, mut y) = (None, None);
            layer.data_bounds(&mut x, &mut y);
            for (side, (axis, bounds)) in [(AxisRef::X, x), (AxisRef::Y, y)].into_iter().enumerate()
            {
                present[side] |= bounds.is_some();
                if !present[side] {
                    layer.visit_axis_values(side == 0, &axis, |column, included| {
                        present[side] |= included && column.as_numeric().is_none();
                        Ok(())
                    })?;
                }
            }
        }
    }
    Ok(present == [true, true])
}

/// Validate declared visible axes and gather real trainable domains from added layers.
#[allow(
    clippy::too_many_lines,
    reason = "axis validation across x/y numeric and categorical modes"
)]
pub(crate) fn prepare(
    source: &PlotDescription,
    inputs: [crate::orchestrator::registration::PrimaryInput<'_>; 2],
    scientific_overlays: &[crate::orchestrator::scientific_overlay::ScientificOverlaySlot<'_>],
    temporal_axes: [Option<&crate::coordinates::time::PreparedTemporalAxis>; 2],
) -> Result<PreparedDrawing> {
    use crate::orchestrator::scientific_overlay::OverlayBounds;
    let bounds = inputs.map(|input| {
        if input.window.is_some() {
            OverlayBounds::Observed
        } else {
            OverlayBounds::Automatic
        }
    });
    let mut x_acc: Option<(f64, f64)> = None;
    let mut y_acc: Option<(f64, f64)> = None;
    let mut x_cats: Option<Vec<CategoryEntry>> = None;
    let mut y_cats: Option<Vec<CategoryEntry>> = None;

    for entry in source.added_layers_spec() {
        match &entry.content {
            crate::builder::AddedLayerContent::Authored(layer) => {
                layer.data_bounds(&mut x_acc, &mut y_acc);
                let _ = layer.visit_axis_values(true, &AxisRef::X, |col, include_bounds| {
                    if include_bounds
                        && matches!(
                            col,
                            crate::data::AxisValues::Category(_) | crate::data::AxisValues::Keys(_)
                        )
                    {
                        push_authored_axis_categories(
                            source,
                            Some(col),
                            None,
                            x_cats.get_or_insert_with(Vec::new),
                        );
                    }
                    Ok(())
                });
                let _ = layer.visit_axis_values(false, &AxisRef::Y, |col, include_bounds| {
                    if include_bounds
                        && matches!(
                            col,
                            crate::data::AxisValues::Category(_) | crate::data::AxisValues::Keys(_)
                        )
                    {
                        push_authored_axis_categories(
                            source,
                            Some(col),
                            None,
                            y_cats.get_or_insert_with(Vec::new),
                        );
                    }
                    Ok(())
                });
            }
            crate::builder::AddedLayerContent::Scientific(sci) => {
                if !sci.visible {
                    continue;
                }
                let on_primary_x = !matches!(sci.x_axis, Some(AxisRef::Secondary { .. }));
                let on_primary_y = !matches!(sci.y_axis, Some(AxisRef::Secondary { .. }));
                let Some(ov) = crate::orchestrator::scientific_overlay::find_prepared_overlay(
                    scientific_overlays,
                    entry.slot,
                ) else {
                    continue;
                };
                if on_primary_x && sci.domain_use.includes_x() {
                    crate::orchestrator::scientific_overlay::overlay_axis_bounds(
                        bounds[0], ov, true, &mut x_acc,
                    );
                    if let Some(src_cats) =
                        crate::orchestrator::scientific_overlay::overlay_categories(ov, true)
                    {
                        push_prepared_overlay_categories(
                            src_cats,
                            x_cats.get_or_insert_with(Vec::new),
                        );
                    }
                }
                if on_primary_y && sci.domain_use.includes_y() {
                    crate::orchestrator::scientific_overlay::overlay_axis_bounds(
                        bounds[1], ov, false, &mut y_acc,
                    );
                    if let Some(src_cats) =
                        crate::orchestrator::scientific_overlay::overlay_categories(ov, false)
                    {
                        push_prepared_overlay_categories(
                            src_cats,
                            y_cats.get_or_insert_with(Vec::new),
                        );
                    }
                }
            }
        }
    }

    let [x_explicit, y_explicit] =
        inputs.map(|input| input.window.map(crate::layout::RawWindow::pair));
    for (input, observed) in inputs.into_iter().zip([x_acc, y_acc]) {
        if input.grouped && input.window.is_some() && input.spec.scale.is_nonlinear() {
            if let Some(range) = observed {
                input.spec.scale.validate_observations(range)?;
            }
        }
    }
    let mut x_range = if let Some(temp) = temporal_axes[0] {
        Some(temp.display_extent()?)
    } else {
        x_explicit.or_else(|| expand_singleton(x_acc, &inputs[0].spec.scale))
    };
    let mut y_range = if let Some(temp) = temporal_axes[1] {
        Some(temp.display_extent()?)
    } else {
        y_explicit.or_else(|| expand_singleton(y_acc, &inputs[1].spec.scale))
    };
    if x_range.is_none() {
        if let Some(cats) = &x_cats {
            if !cats.is_empty() {
                #[expect(clippy::cast_precision_loss, reason = "bounded category count")]
                let hi = (cats.len().saturating_sub(1)) as f64 + 0.5;
                x_range = Some((-0.5, hi));
            }
        }
    }
    if y_range.is_none() {
        if let Some(cats) = &y_cats {
            if !cats.is_empty() {
                #[expect(clippy::cast_precision_loss, reason = "bounded category count")]
                let hi = (cats.len().saturating_sub(1)) as f64 + 0.5;
                y_range = Some((-0.5, hi));
            }
        }
    }

    // Extend with explicit `Include` guides if present.
    if temporal_axes[0].is_none() && x_explicit.is_none() {
        if let Some(r) = x_range.as_mut() {
            crate::plots::shared_x::prepared::extend_range_with_guides(
                source,
                true,
                None,
                scientific_overlays,
                r,
            );
        }
    }
    if temporal_axes[1].is_none() && y_explicit.is_none() {
        if let Some(r) = y_range.as_mut() {
            crate::plots::shared_x::prepared::extend_range_with_guides(
                source,
                false,
                None,
                scientific_overlays,
                r,
            );
        }
    }

    // Verify every requested visible axis has an actual scientific domain or trainable data.
    for axis in source.drawing_axes_spec() {
        match axis {
            AxisRef::X if x_range.is_none() => {
                return Err(Error::Data(
                    "Drawing axis \"x\" requires an explicit domain (x_limits) or trainable data from an added layer; blank drawings do not fabricate [0, 1] observations".into(),
                ));
            }
            AxisRef::Y if y_range.is_none() => {
                return Err(Error::Data(
                    "Drawing axis \"y\" requires an explicit domain (y_limits) or trainable data from an added layer; blank drawings do not fabricate [0, 1] observations".into(),
                ));
            }
            AxisRef::Secondary { side, index } => {
                let exists = source
                    .secondary_axes_spec()
                    .iter()
                    .filter(|s| s.side() == *side)
                    .nth(*index)
                    .is_some();
                if !exists {
                    return Err(Error::Data(
                        format!(
                            "Drawing axis references undeclared secondary axis {side:?}[{index}]"
                        )
                        .into(),
                    ));
                }
            }
            _ => {}
        }
    }

    Ok(PreparedDrawing {
        x_range,
        y_range,
        x_categories: x_cats,
        y_categories: y_cats,
    })
}

fn expand_singleton(range: Option<(f64, f64)>, scale: &AxisScale) -> Option<(f64, f64)> {
    let (lo, hi) = range?;
    if (hi - lo).abs() > 0.0 {
        return Some((lo, hi));
    }
    match scale {
        AxisScale::Log10 | AxisScale::Log { .. } if lo > 0.0 => Some((lo * 0.5, lo * 2.0)),
        _ => Some((lo - 0.5, hi + 0.5)),
    }
}

/// Minimum body extent for a blank `Drawing`.
pub(crate) fn intrinsic_body_minimum() -> (f64, f64) {
    (1.0, 1.0)
}

/// Measure a `Drawing` owner: zero gutters/axes when `.axes(...)` is empty,
/// standard measured axes for requested `X` and/or `Y`.
#[expect(
    clippy::too_many_lines,
    reason = "measures optional x/y axes or completely gutterless blank drawing viewport"
)]
pub(crate) fn measure(
    context: &PlotMeasureContext<'_, '_>,
    request: &TextRequestContext<'_, '_>,
) -> std::result::Result<PlotRenderResult, PlanError> {
    let source = context.registered.source;
    let crate::orchestrator::registration::FamilyRef::Drawing(prepared) =
        context.registered.family.as_ref()
    else {
        return Err(PlanError::from(Error::Render(
            "Drawing measure called with non-Drawing registration".into(),
        )));
    };
    let show_x = source.drawing_axes_spec().contains(&AxisRef::X);
    let show_y = source.drawing_axes_spec().contains(&AxisRef::Y);
    let show_secondary = source
        .drawing_axes_spec()
        .iter()
        .any(|a| matches!(a, AxisRef::Secondary { .. }))
        || !source.secondary_axes_spec().is_empty();
    let (canvas_w, canvas_h) = context
        .assignment
        .local
        .dimensions
        .canvas_size()
        .layout_dimensions()?;
    let raw_panel = if show_x || show_y || show_secondary || context.canvas.is_some() {
        context.assignment.local.body
    } else {
        PixelRect::new(0.0, canvas_w, 0.0, canvas_h)
    };
    let (horiz_spec, horiz_visible) = context.registered.local_ticks(0);
    let (vert_spec, vert_visible) = context.registered.local_ticks(1);
    let show_x = show_x && horiz_visible;
    let show_y = show_y && vert_visible;
    let inset_box = crate::orchestrator::coordinates_extras::inset_panel_box_for_panel(
        raw_panel.as_tuple(),
        context.registered,
    );
    let pw = (inset_box.1 - inset_box.0).max(1.0);
    let ph = (inset_box.3 - inset_box.2).max(1.0);
    // When no domain was supplied and the axis is hidden, map 1:1 to panel CSS pixels
    // without fabricating any visible axis or `[0, 1]` placeholder observations.
    let x_range = horiz_spec
        .window
        .map(|w| (w.lower, w.upper))
        .or(prepared.x_range)
        .unwrap_or((0.0, pw));
    let y_range = vert_spec
        .window
        .map(|w| (w.lower, w.upper))
        .or(prepared.y_range)
        .unwrap_or((0.0, ph));
    let mut ranges = [x_range, y_range];
    for (side, axis) in context.registered.axes.sources().iter().enumerate() {
        if axis.canvas.is_some() {
            ranges[side] = context.axis_range(
                [
                    crate::layout::AxisSide::Bottom,
                    crate::layout::AxisSide::Left,
                ][side],
            )?;
        }
    }
    let projection = crate::layout::interior::coordinate::projection_for_panel(
        context.registered,
        raw_panel,
        ranges,
        [
            prepared.x_categories.as_ref().map(Vec::len),
            prepared.y_categories.as_ref().map(Vec::len),
        ],
    )?;

    let mut layout = Layout::envelope(raw_panel);
    layout.projection = projection;

    let x_domain = if prepared.x_categories.is_some() {
        AxisDomain::Categorical
    } else {
        AxisDomain::Continuous
    };
    let y_domain = if prepared.y_categories.is_some() {
        AxisDomain::Categorical
    } else {
        AxisDomain::Continuous
    };

    let (axes_plan, decoration_mode, grid_axis_gutters) = if show_x || show_y {
        let assigned = context
            .axis_pair(crate::orchestrator::assignment::AxisPairScope::Pair)?
            .axes;
        let numeric_binding = context.registered.axis_numeric_binding(context.operation)?;
        if show_x {
            if let Some(cats) = &prepared.x_categories {
                if let Some(prep) = context.registered.axes.categories(0) {
                    layout.x_axis.ticks =
                        crate::data::source::collect_source(prep.ticks.iter().map(|tick| {
                            Ok(crate::layout::DisplayTick::new(
                                tick.position,
                                crate::data::source::copy_source_string(&tick.label)?,
                            ))
                        }))?;
                } else {
                    let key_entries: Vec<(&str, &crate::data::RawKey, Option<&str>, bool)> = cats
                        .iter()
                        .map(|e| {
                            (
                                e.raw.as_str(),
                                &e.key,
                                e.source_display.as_deref(),
                                e.from_host,
                            )
                        })
                        .collect();
                    let display = source
                        .resolve_axis_key_domain("x-axis categories", &key_entries)
                        .map_err(PlanError::from)?;
                    #[expect(clippy::cast_precision_loss, reason = "bounded category index")]
                    let ticks: Vec<_> = display
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| crate::layout::DisplayTick::new(i as f64, label))
                        .collect();
                    layout.x_axis.ticks = ticks;
                }
            } else {
                let ticks = assigned[0].layout_ticks(
                    context.registered,
                    &layout.projection,
                    crate::layout::AxisSide::Bottom,
                    request,
                    context.fit_scope(),
                    numeric_binding,
                )?;
                layout.x_axis.ticks = ticks.ticks;
                layout.x_axis.temporal_context = ticks.temporal_context;
                layout.x_axis.explicit_ticks = ticks.source == crate::layout::TickSource::EXACT;
                if assigned[0].base.source.temporal.is_some() || layout.x_axis.explicit_ticks {
                    layout.x_axis.source = ticks.source;
                }
            }
            layout.x_axis.label = context.registered.axes.copy_label(0)?;
        } else {
            layout.x_axis.ticks.clear();
            layout.x_axis.label = None;
        }
        if show_y {
            if let Some(cats) = &prepared.y_categories {
                if let Some(prep) = context.registered.axes.categories(1) {
                    layout.y_axis.ticks =
                        crate::data::source::collect_source(prep.ticks.iter().map(|tick| {
                            Ok(crate::layout::DisplayTick::new(
                                tick.position,
                                crate::data::source::copy_source_string(&tick.label)?,
                            ))
                        }))?;
                } else {
                    let key_entries: Vec<(&str, &crate::data::RawKey, Option<&str>, bool)> = cats
                        .iter()
                        .map(|e| {
                            (
                                e.raw.as_str(),
                                &e.key,
                                e.source_display.as_deref(),
                                e.from_host,
                            )
                        })
                        .collect();
                    let display = source
                        .resolve_axis_key_domain("y-axis categories", &key_entries)
                        .map_err(PlanError::from)?;
                    #[expect(clippy::cast_precision_loss, reason = "bounded category index")]
                    let ticks: Vec<_> = display
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| crate::layout::DisplayTick::new(i as f64, label))
                        .collect();
                    layout.y_axis.ticks = ticks;
                }
            } else {
                let ticks = assigned[1].layout_ticks(
                    context.registered,
                    &layout.projection,
                    crate::layout::AxisSide::Left,
                    request,
                    context.fit_scope(),
                    numeric_binding,
                )?;
                layout.y_axis.ticks = ticks.ticks;
                layout.y_axis.temporal_context = ticks.temporal_context;
                layout.y_axis.explicit_ticks = ticks.source == crate::layout::TickSource::EXACT;
                if assigned[1].base.source.temporal.is_some() || layout.y_axis.explicit_ticks {
                    layout.y_axis.source = ticks.source;
                }
            }
            layout.y_axis.label = context.registered.axes.copy_label(1)?;
        } else {
            layout.y_axis.ticks.clear();
            layout.y_axis.label = None;
        }
        let axes = layout.measure_axes(
            &request.with_text_projection(
                context.registered,
                &layout,
                context.assignment.local.dimensions,
            ),
            context.fit_scope(),
            std::array::from_fn(|side| {
                let mut input = assigned[side].semantic_inputs();
                input
                    .text_layout
                    .clone_from(&request.text_layouts.ticks[side]);
                input
            }),
        )?;
        (Some(axes), DecorationMode::Standard, None)
    } else {
        layout.x_axis.ticks.clear();
        layout.y_axis.ticks.clear();
        (None, DecorationMode::SelfManaged, Some([0.0; 4]))
    };

    let marks = crate::data::source::source_arc(SelectedMarkPlan {
        payload: crate::layout::interior::MarkPayload::Drawing(DrawingPayload),
        geometry: crate::render::geometry::GeometrySnapshot::new(),
    })?;

    Ok(PlotRenderResult {
        layout,
        axes: axes_plan,
        grid_axis_gutters,
        x_domain,
        y_domain,
        significance: None,
        discrete_guide: crate::orchestrator::registration::guide_descriptor(Some(
            context.registered,
        ))?,
        decoration_mode,
        x_tick_keys: prepared
            .x_categories
            .as_ref()
            .map(|v| v.iter().map(|e| e.raw.clone()).collect()),
        y_tick_keys: prepared
            .y_categories
            .as_ref()
            .map(|v| v.iter().map(|e| e.raw.clone()).collect()),
        deferred_annotation_text: Vec::new(),
        producer_text: Vec::new(),
        panel_text: Vec::new(),
        self_managed_legend: None,
        matrix_axes: None,
        marks: Some(marks),
        annotations: None,
        numeric_presentation: None,
        primary_context: None,
        borrowed_axes: None,
        frozen_primary_scaled: [None, None],
        secondary_axes: None,
    })
}
