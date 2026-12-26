//! Blank authorable 2D drawing area (`Plot<kind::Drawing>` / `Drawing`, `01`).
//!
//! When no axes are declared via `.axes(...)`, a `Drawing` produces zero axis
//! spines, ticks, default gridlines, or axis gutters and never fabricates `[0, 1]`
//! placeholder observations. Requesting visible `X` or `Y` axes without either
//! explicit limits/categories or trainable data fails naming the missing axis.

use crate::builder::PlotDescription;
use crate::coordinates::{AxisRef, AxisScale};
use crate::decorations::legend::discrete::scoped::GuideUse;
use crate::layout::fit::PlanError;
use crate::layout::interior::SelectedMarkPlan;
use crate::layout::Layout;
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
        if entry.guide().is_some() {
            continue;
        }
        if present == [true, true] {
            break;
        }
        if entry.as_scientific().is_some_and(|sci| sci.visible) {
            return Ok(true);
        }
        if let crate::builder::AddedLayerContent::Authored(layer) = &entry.content {
            if layer.stat.is_some() {
                if layer.visible && !layer.elements.is_empty() {
                    return Ok(true);
                }
                continue;
            }
            let (mut x, mut y) = (None, None);
            layer.data_bounds([None; 2], &mut x, &mut y)?;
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
    linked: [bool; 2],
) -> Result<PreparedDrawing> {
    use crate::orchestrator::scientific_overlay::OverlayBounds;
    let bounds = inputs.map(|input| {
        if input.window.is_some() {
            OverlayBounds::Observed
        } else {
            OverlayBounds::automatic(&input.spec.scale)
        }
    });
    let mut x_acc: Option<(f64, f64)> = None;
    let mut y_acc: Option<(f64, f64)> = None;
    let mut x_cats: Option<Vec<CategoryEntry>> = None;
    let mut y_cats: Option<Vec<CategoryEntry>> = None;

    for entry in source.added_layers_spec() {
        // References may extend an existing domain below, never supply one.
        if entry.guide().is_some() {
            continue;
        }
        match &entry.content {
            crate::builder::AddedLayerContent::Authored(layer) => {
                for layer in crate::orchestrator::scientific_overlay::stat::views(
                    scientific_overlays,
                    entry.slot,
                    layer,
                ) {
                    layer.data_bounds(
                        inputs.map(|input| Some(&input.spec.scale)),
                        &mut x_acc,
                        &mut y_acc,
                    )?;
                    layer.visit_axis_values(true, &AxisRef::X, |col, include_bounds| {
                        if include_bounds
                            && matches!(
                                col,
                                crate::data::AxisValues::Category(_)
                                    | crate::data::AxisValues::Keys(_)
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
                    })?;
                    layer.visit_axis_values(false, &AxisRef::Y, |col, include_bounds| {
                        if include_bounds
                            && matches!(
                                col,
                                crate::data::AxisValues::Category(_)
                                    | crate::data::AxisValues::Keys(_)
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
                    })?;
                }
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
                bounds[0],
                r,
            )?;
        }
    }
    if temporal_axes[1].is_none() && y_explicit.is_none() {
        if let Some(r) = y_range.as_mut() {
            crate::plots::shared_x::prepared::extend_range_with_guides(
                source,
                false,
                None,
                scientific_overlays,
                bounds[1],
                r,
            )?;
        }
    }

    // Verify every requested visible axis has an actual scientific domain or trainable data.
    for axis in source.drawing_axes_spec() {
        match axis {
            AxisRef::X if !linked[0] && x_range.is_none() => {
                return Err(Error::Data(
                    "Drawing axis \"x\" requires an explicit domain (x_limits) or trainable data from an added layer; blank drawings do not fabricate [0, 1] observations".into(),
                ));
            }
            AxisRef::Y if !linked[1] && y_range.is_none() => {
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

pub(crate) fn axisless(source: &PlotDescription) -> bool {
    source.kind() == crate::plots::PlotKind::Drawing
        && source.drawing_axes_spec().is_empty()
        && source.secondary_axes_spec().is_empty()
}

/// Bare Drawing roots and private training hosts use the entire page.
/// A real root owns the padding of either selected theme slot. A direct
/// declaration's host only borrows the destination's appearance.
pub(crate) fn borderless_root(
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
) -> bool {
    let source = registered.source;
    axisless(source)
        && source.prose().iter().all(Option::is_none)
        && !source.has_rail_components()
        && (source.panel_root.is_some() || source.standalone_theme_spec().is_none())
        && (registered.guide.descriptor.is_none()
            || crate::orchestrator::registration::discrete_guide_use(source, Some(registered))
                != GuideUse::Local)
}

/// Minimum body extent for a blank `Drawing`.
pub(crate) fn intrinsic_body_minimum() -> (f64, f64) {
    (1.0, 1.0)
}

/// A hidden axis can fall back to CSS for drawing primitives, but never
/// for a scientific guide. Only the guide's data dimensions need a domain.
fn validate_guide_domain(source: &PlotDescription, side: usize) -> Result<()> {
    for layer in source
        .added_layers_spec()
        .iter()
        .filter_map(|e| e.as_authored())
    {
        if !layer.visible {
            continue;
        }
        let axis = [layer.x_axis.as_ref(), layer.y_axis.as_ref()][side];
        crate::elements::ops::visit_authored(&layer.elements, (), |el, ()| {
            if el.get_visible() == Some(false) {
                return Ok(None);
            }
            if el.get_guide().is_some_and(|g| g.uses_axis(side == 0)) {
                let explicit = el.get_transform().and_then(|tf| {
                    if side == 0 {
                        tf.get_x_axis()
                    } else {
                        tf.get_y_axis()
                    }
                });
                if !matches!(explicit.or(axis), Some(AxisRef::Secondary { .. })) {
                    let name = ["x", "y"][side];
                    return Err(Error::Data(format!(
                        "reference guide requires a scientific {name} domain; supply {name}_limits or use Placement::projection_from"
                    ).into()));
                }
            }
            Ok(Some(()))
        })?;
    }
    Ok(())
}

/// Measure a `Drawing` owner: zero gutters/axes when `.axes(...)` is empty,
/// standard measured axes for requested `X` and/or `Y`.
pub(crate) fn measure(
    context: &PlotMeasureContext<'_, '_>,
    request: &TextRequestContext<'_, '_>,
) -> std::result::Result<PlotRenderResult, PlanError> {
    let crate::orchestrator::registration::FamilyRef::Drawing(prepared) =
        context.registered.family.as_ref()
    else {
        return Err(PlanError::from(Error::Render(
            "Drawing measure called with non-Drawing registration".into(),
        )));
    };
    // The owner has already allocated root prose, rails and guides.
    // Use the same body for the projection, clip, report and picking.
    let raw_panel = context.assignment.local.body;
    let (horiz_spec, _) = context.registered.local_ticks(0);
    let (vert_spec, _) = context.registered.local_ticks(1);

    let inset_box = crate::orchestrator::coordinates_extras::inset_panel_box_for_panel(
        raw_panel.as_tuple(),
        context.registered,
    )?;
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
        if axis.canvas.is_some() || context.registered.policy.is_measurement(side) {
            ranges[side] = context.axis_range(
                [
                    crate::layout::AxisSide::Bottom,
                    crate::layout::AxisSide::Left,
                ][side],
            )?;
        } else if [prepared.x_range, prepared.y_range][side].is_none()
            && [horiz_spec.window, vert_spec.window][side].is_none()
        {
            validate_guide_domain(context.registered.source, side)?;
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

    let mut result = if (0..2).any(|side| context.registered.component_axis_visible(side)) {
        crate::layout::interior::InteriorRoute::measure_pair(context, request, projection, None)?
    } else {
        measure_viewport(context, request, projection)?
    };
    result.marks = Some(crate::data::source::source_arc(SelectedMarkPlan {
        payload: crate::layout::interior::MarkPayload::Drawing(DrawingPayload),
        geometry: crate::render::geometry::GeometrySnapshot::new(),
    })?);
    Ok(result)
}

// Blank and secondary-only drawings retain their gutterless viewport.
// Explicit grids need the actual clip and grid theme, but no default frame.
fn measure_viewport(
    context: &PlotMeasureContext<'_, '_>,
    request: &TextRequestContext<'_, '_>,
    projection: crate::layout::Projection,
) -> std::result::Result<PlotRenderResult, PlanError> {
    let mut layout = Layout::envelope(projection.panel_box());
    layout.projection = projection;
    let mut result = PlotRenderResult::new(
        layout,
        crate::orchestrator::registration::guide_descriptor(Some(context.registered))?,
    );
    // A local legend needs the standard guide allocation and paint passes
    // even when neither axis is declared. Its axes plan is gutterless.
    let local_guide =
        context.guides.use_kind == GuideUse::Local && context.guides.local_guide.is_some();
    if !local_guide {
        result.decoration_mode = DecorationMode::SelfManaged;
    }
    result.grid_axis_gutters = Some([0.; 4]);
    for (side, (domain, keys)) in [
        (&mut result.x_domain, &mut result.x_tick_keys),
        (&mut result.y_domain, &mut result.y_tick_keys),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(categories) = context.registered.axes.categories(side) {
            *domain = AxisDomain::Categorical;
            *keys = Some(crate::data::source::collect_source(
                categories
                    .raw
                    .iter()
                    .map(|level| crate::data::source::copy_source_string(level)),
            )?);
        }
    }
    if local_guide || !context.registered.source.grid_lines_spec().is_empty() {
        result.axes = Some(result.layout.measure_axes_with_inputs(
            request,
            context.fit_scope(),
            context.semantic_inputs(crate::orchestrator::assignment::AxisPairScope::Pair)?,
            || {
                let mut inputs = crate::layout::CoordinateLayoutInputs::new(request)?;
                inputs.axes = inputs.axes.frame(None)?;
                Ok(inputs)
            },
        )?);
    }
    Ok(result)
}
