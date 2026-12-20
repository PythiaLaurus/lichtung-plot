//! Plot-attached [`crate::coordinates::GridLines`] resolution and geometry.

use std::collections::HashMap;

use super::{Axis, AxisSide, AxisSystemPlan, GridPlan, Projection};
use crate::coordinates::{Axis as AxisDecl, AxisRef, AxisSource, GridInput, GridLines};
use crate::data::InstanceId;
use crate::layout::fit::{self, FitScope, PlanError};
use crate::layout::panel::cells;
use crate::layout::panel::projection::axis_quanta;
use crate::numeric::source::{AxisNumericPhase, AxisRequest, NumericBinding};
use crate::orchestrator::registration::PlotRegistration;
use crate::orchestrator::root::{
    BorrowedAxisTarget, PreparedGridLineSource, PreparedPlotGridLines,
};
use crate::render::backend::Point2D;
use crate::text::TextRequestContext;
use crate::Error;

struct CachedStandaloneGrid {
    range: (f64, f64),
    projection: Projection,
    major_ticks: Vec<(f64, Option<f64>)>,
    major_source: crate::layout::TickSource,
    major_coords: Option<Vec<f64>>,
    minor_coords: Option<Vec<f64>>,
}

impl CachedStandaloneGrid {
    fn new(
        range: (f64, f64),
        projection: Projection,
        major_ticks: Vec<(f64, Option<f64>)>,
        major_source: crate::layout::TickSource,
    ) -> Self {
        Self {
            range,
            projection,
            major_ticks,
            major_source,
            major_coords: None,
            minor_coords: None,
        }
    }
}

fn non_numeric_grid<'a>(
    source: &AxisSource,
    panel: crate::layout::PixelRect,
    theme: &TextRequestContext<'_, '_>,
    binding: &impl Fn() -> Result<NumericBinding<'a>, Error>,
) -> Result<CachedStandaloneGrid, Error> {
    let range = source.range()?;
    let projection = source.projection(panel, range)?;
    if let Some(temporal) = source.temporal() {
        let plan = temporal.layout_ticks(
            source.standalone_spec(),
            &projection,
            source.orientation(),
            theme,
            binding()?,
            false,
        )?;
        let ticks = crate::data::source::collect_source(
            plan.ticks
                .into_iter()
                .map(|tick| Ok((tick.position, tick.scaled))),
        )?;
        return Ok(CachedStandaloneGrid::new(
            range,
            projection,
            ticks,
            plan.source,
        ));
    }
    // Category selection and aliases affect labels only. Every distinct key
    // contributes one native band, even when display labels would collide.
    let keys = source
        .category_keys()
        .expect("non-temporal categorical ruler");
    let mut counts = [None; 2];
    counts[usize::from(!source.side.is_horizontal())] = Some(keys.len());
    let ticks =
        crate::layout::panel::category_ticks(keys, false, false, |position, _| (position, None))?;
    Ok(CachedStandaloneGrid::new(
        range,
        projection.with_categories(counts),
        ticks,
        crate::layout::TickSource::SUPPLIED,
    ))
}

fn push_grid_line(
    lines: &mut Vec<[Point2D; 2]>,
    horizontal: bool,
    coord: f64,
    (x0, x1, y0, y1): (f64, f64, f64, f64),
) -> Result<(), Error> {
    if lines.len() == lines.capacity() {
        let additional = lines.capacity().max(8);
        fit::reserve(lines, additional, "grid lines")?;
    }
    lines.push(if horizontal {
        [Point2D::new(coord, y0), Point2D::new(coord, y1)]
    } else {
        [Point2D::new(x0, coord), Point2D::new(x1, coord)]
    });
    Ok(())
}

fn emit_cached_coords(
    lines: &mut Vec<[Point2D; 2]>,
    horizontal: bool,
    coords: &[f64],
    bounds: (f64, f64, f64, f64),
) -> Result<(), Error> {
    if coords.is_empty() {
        return Ok(());
    }
    let spare = lines.capacity() - lines.len();
    if spare < coords.len() {
        let additional = lines.capacity().max(8).max(coords.len());
        fit::reserve(lines, additional, "grid lines")?;
    }
    let (x0, x1, y0, y1) = bounds;
    for &coord in coords {
        crate::operation::check()?;
        lines.push(if horizontal {
            [Point2D::new(coord, y0), Point2D::new(coord, y1)]
        } else {
            [Point2D::new(x0, coord), Point2D::new(x1, coord)]
        });
    }
    Ok(())
}

type SelectedMajor = (Vec<(f64, Option<f64>)>, crate::layout::TickSource);

fn select_standalone_major_positions<'a>(
    axis: &AxisDecl,
    projection: &Projection,
    range: (f64, f64),
    theme: &TextRequestContext<'_, '_>,
    binding: &impl Fn() -> Result<NumericBinding<'a>, Error>,
    scope: &FitScope,
) -> std::result::Result<SelectedMajor, PlanError> {
    if let Some(exact) = axis.exact_numeric_ticks() {
        let ticks = crate::data::source::collect_source(
            (0..exact.len()).map(|index| Ok((exact.position(index), None))),
        )?;
        return Ok((ticks, crate::layout::TickSource::EXACT));
    }
    let side = axis.orientation();
    let options = axis.get_options();
    let parallel_span = if axis.side().is_horizontal() {
        projection.panel_box().width()
    } else {
        projection.panel_box().height()
    };
    let limits = projection.axis_mapping(side).scaled_range;
    let request = AxisRequest::for_axis(
        binding()?,
        if axis.side().is_horizontal() {
            AxisRef::X
        } else {
            AxisRef::Y
        },
        options.format.as_deref(),
        &options.generation,
        crate::numeric::context::DomainInfo::axis(
            limits,
            options.scale.clone(),
            axis.numeric_provenance(),
            Some(range),
        ),
        AxisNumericPhase::Positions {
            parallel_span,
            capture_operands: false,
        },
    );
    let plan = crate::layout::NumericTickPlan::measure_selected_source(
        range,
        options.generation.clone(),
        crate::layout::panel::TickCoordinates::Data,
        projection,
        side,
        theme,
        Some(&request),
        scope,
        None,
    )?;
    let ticks = crate::data::source::collect_source(
        plan.ticks
            .into_iter()
            .map(|tick| Ok((tick.position, tick.scaled))),
    )?;
    Ok((ticks, plan.source))
}

fn append_self_grid_lines(
    minor: bool,
    side: usize,
    target_axes: &AxisSystemPlan,
    bounds: (f64, f64, f64, f64),
    lines: &mut Vec<[Point2D; 2]>,
) -> Result<(), Error> {
    let horizontal = side == 0;
    if !target_axes.component_visible[side] {
        return Ok(());
    }
    let frozen = target_axes.frozen_axis(side);
    if minor {
        for &(_, seg, _) in &frozen.minor_ticks {
            crate::operation::check()?;
            let coord = if horizontal { seg[0].x } else { seg[0].y };
            push_grid_line(lines, horizontal, coord, bounds)?;
        }
    } else {
        for tick in &frozen.ticks {
            crate::operation::check()?;
            let coord = if horizontal {
                tick.segment[0].x
            } else {
                tick.segment[0].y
            };
            push_grid_line(lines, horizontal, coord, bounds)?;
        }
    }
    Ok(())
}

fn append_borrowed_secondary_grid_lines(
    grid: &GridLines,
    measured: &crate::spec::PlotRenderResult,
    target_panel: crate::layout::PixelRect,
    scope: &FitScope,
    lines: &mut Vec<[Point2D; 2]>,
) -> std::result::Result<(), PlanError> {
    let reference = grid
        .get_axis()
        .borrowed_ref()
        .expect("secondary gridline source reference");
    if !matches!(reference.axis, AxisRef::Secondary { .. }) {
        return Err(Error::Render(
            "secondary gridline requires a secondary source reference".into(),
        )
        .into());
    }
    let captured = measured
        .secondary_axes
        .as_deref()
        .and_then(|axes| axes.iter().find(|entry| entry.axis == reference.axis))
        .ok_or_else(|| {
            Error::Render("borrowed secondary gridlines source was not captured".into())
        })?;
    let source = &captured.frozen;
    if !source.visible {
        return Ok(());
    }
    let bounds = target_panel.as_tuple();
    let (x0, x1, y0, y1) = bounds;
    let horizontal = grid.get_axis().side().is_horizontal();
    let dest_axis_side = grid.get_axis().orientation();
    let projection = Projection::from_borrowed_mapping(horizontal, target_panel, &source.mapping)?;
    if grid.is_minor() {
        let minor_scaled = source.minor_scaled.as_deref();
        for (index, tick) in source.axis.minor_ticks.iter().enumerate() {
            crate::operation::check()?;
            let (px, py) = Axis::project_minor_tick(
                &projection,
                dest_axis_side,
                tick.position,
                index,
                minor_scaled,
                None,
            )?;
            if !px.is_finite() || !py.is_finite() {
                continue;
            }
            let (coord, lo, hi) = if horizontal {
                (px, x0, x1)
            } else {
                (py, y0, y1)
            };
            if coord < lo - 0.5 || coord > hi + 0.5 {
                continue;
            }
            push_grid_line(lines, horizontal, coord, bounds)?;
        }
    } else {
        let (start, end) = if horizontal { (x0, x1) } else { (y0, y1) };
        let (origin, span) = axis_quanta(start, end)?;
        for (index, tick) in source.axis.ticks.iter().enumerate() {
            crate::operation::check()?;
            let coord = cells::project_major_center(
                tick.position,
                tick.scaled,
                index,
                source.axis.source,
                &projection,
                dest_axis_side,
                origin,
                span,
                None,
                scope,
            )?;
            if !coord.is_finite() {
                continue;
            }
            push_grid_line(lines, horizontal, coord, bounds)?;
        }
    }
    Ok(())
}
fn append_borrowed_grid_lines(
    grid: &GridLines,
    side: usize,
    measured: &crate::spec::PlotRenderResult,
    target_panel: crate::layout::PixelRect,
    scope: &FitScope,
    lines: &mut Vec<[Point2D; 2]>,
) -> std::result::Result<(), PlanError> {
    if matches!(
        grid.get_axis()
            .borrowed_ref()
            .map(|reference| &reference.axis),
        Some(AxisRef::Secondary { .. })
    ) {
        return append_borrowed_secondary_grid_lines(grid, measured, target_panel, scope, lines);
    }
    if measured
        .axes
        .as_ref()
        .is_none_or(|axes| !axes.component_visible[side])
    {
        return Ok(());
    }
    let bounds = target_panel.as_tuple();
    let (x0, x1, y0, y1) = bounds;
    let horizontal = grid.get_axis().side().is_horizontal();
    let dest_axis_side = grid.get_axis().orientation();
    let source_axis_side = [AxisSide::Bottom, AxisSide::Left][side];
    let source_layout = &measured.layout;
    let source_capture = measured
        .borrowed_axes
        .as_deref()
        .and_then(|axes| axes[side].as_ref());
    let source_nonlinear = !source_layout
        .projection
        .axis_mapping(source_axis_side)
        .scale
        .is_linear();
    let projection =
        source_layout
            .projection
            .reproject_axis(source_axis_side, horizontal, target_panel)?;
    let source_axis = [&source_layout.x_axis, &source_layout.y_axis][side];
    if grid.is_minor() {
        let minor_scaled = super::independent::validated_scaled(
            source_capture.and_then(|capture| capture.minor_scaled.as_deref()),
            source_axis.minor_ticks.len(),
            source_nonlinear,
            "minor",
        )?;
        for (index, minor) in source_axis.minor_ticks.iter().enumerate() {
            crate::operation::check()?;
            let (px, py) = Axis::project_minor_tick(
                &projection,
                dest_axis_side,
                minor.position,
                index,
                minor_scaled,
                None,
            )?;
            if !px.is_finite() || !py.is_finite() {
                continue;
            }
            let (coord, lo, hi) = if horizontal {
                (px, x0, x1)
            } else {
                (py, y0, y1)
            };
            if coord < lo - 0.5 || coord > hi + 0.5 {
                continue;
            }
            push_grid_line(lines, horizontal, coord, bounds)?;
        }
    } else if let Some(tracks) = source_axis.reproject_cells(target_panel, dest_axis_side) {
        for (start, end) in tracks {
            crate::operation::check()?;
            push_grid_line(lines, horizontal, f64::midpoint(start, end), bounds)?;
        }
    } else {
        let major_scaled = super::independent::validated_scaled(
            source_capture.and_then(|capture| capture.major_scaled.as_deref()),
            source_axis.ticks.len(),
            source_nonlinear,
            "major",
        )?;
        let (start, end) = if horizontal { (x0, x1) } else { (y0, y1) };
        let (origin, span) = axis_quanta(start, end)?;
        for (index, tick) in source_axis.ticks.iter().enumerate() {
            crate::operation::check()?;
            let override_scaled = major_scaled.map(|values| values[index]);
            let coord = cells::project_major_center(
                tick.position,
                tick.scaled,
                index,
                source_axis.source,
                &projection,
                dest_axis_side,
                origin,
                span,
                override_scaled,
                scope,
            )?;
            push_grid_line(lines, horizontal, coord, bounds)?;
        }
    }
    Ok(())
}

fn compute_standalone_major_coords(
    entry: &CachedStandaloneGrid,
    horizontal: bool,
    dest_axis_side: AxisSide,
    bounds: (f64, f64, f64, f64),
    scope: &FitScope,
) -> std::result::Result<Vec<f64>, PlanError> {
    let (x0, x1, y0, y1) = bounds;
    let (start, end) = if horizontal { (x0, x1) } else { (y0, y1) };
    let (origin, span) = axis_quanta(start, end)?;
    let mut coords = Vec::new();
    fit::reserve(
        &mut coords,
        entry.major_ticks.len(),
        "standalone major grid",
    )?;
    for (index, &(position, scaled)) in entry.major_ticks.iter().enumerate() {
        crate::operation::check()?;
        coords.push(cells::project_major_center(
            position,
            scaled,
            index,
            entry.major_source,
            &entry.projection,
            dest_axis_side,
            origin,
            span,
            None,
            scope,
        )?);
    }
    Ok(coords)
}

fn compute_standalone_minor_coords(
    entry: &CachedStandaloneGrid,
    minor_ticks: &crate::coordinates::MinorTicks,
    horizontal: bool,
    dest_axis_side: AxisSide,
    bounds: (f64, f64, f64, f64),
) -> Result<Vec<f64>, Error> {
    let (x0, x1, y0, y1) = bounds;
    let mapping = entry.projection.axis_mapping(dest_axis_side);
    let major_pos = crate::data::source::collect_source(
        entry.major_ticks.iter().map(|&(position, _)| Ok(position)),
    )?;
    let generated = minor_ticks.generate(&major_pos, entry.range, mapping.scale, mapping.breaks)?;
    let mut coords = Vec::new();
    fit::reserve(
        &mut coords,
        generated.positions.len(),
        "standalone minor grid",
    )?;
    for (index, position) in generated.positions.into_iter().enumerate() {
        crate::operation::check()?;
        let (px, py) = Axis::project_minor_tick(
            &entry.projection,
            dest_axis_side,
            position,
            index,
            None,
            None,
        )?;
        if !px.is_finite() || !py.is_finite() {
            continue;
        }
        let (coord, lo, hi) = if horizontal {
            (px, x0, x1)
        } else {
            (py, y0, y1)
        };
        if coord < lo - 0.5 || coord > hi + 0.5 {
            continue;
        }
        coords.push(coord);
    }
    Ok(coords)
}

#[expect(
    clippy::too_many_arguments,
    reason = "standalone gridline evaluation shares per-target cache, domain, and lazy numeric binding"
)]
fn append_standalone_grid_lines<'s, 'a>(
    grid: &'s GridLines,
    input: Option<&GridInput>,
    target_panel: crate::layout::PixelRect,
    theme: &TextRequestContext<'_, '_>,
    binding: &impl Fn() -> Result<NumericBinding<'a>, Error>,
    scope: &FitScope,
    standalone_cache: &mut HashMap<&'s InstanceId, CachedStandaloneGrid>,
    lines: &mut Vec<[Point2D; 2]>,
) -> std::result::Result<(), PlanError> {
    let identity = grid.get_axis().identity();
    let axis = match input {
        Some(GridInput::Measured(axis)) => axis.as_ref(),
        _ => grid.get_axis(),
    };
    let options = axis.get_options();
    let horizontal = axis.side().is_horizontal();
    let dest_axis_side = axis.orientation();
    if !standalone_cache.contains_key(identity) {
        let entry = if let Some(GridInput::NonNumeric(source)) = input {
            non_numeric_grid(source, target_panel, theme, binding)?
        } else {
            let range = axis.numeric_range()?;
            let breaks = if let Some(GridInput::Breaks(breaks)) = input {
                crate::data::source::collect_source(breaks.iter().copied().map(Ok))?
            } else {
                options.breaks.clone()
            };
            let projection = super::independent::single_channel_projection(
                horizontal,
                target_panel,
                range,
                options.scale.clone(),
                options.reversed,
                breaks,
            )?;
            let (ticks, source) =
                select_standalone_major_positions(axis, &projection, range, theme, binding, scope)?;
            CachedStandaloneGrid::new(range, projection, ticks, source)
        };
        standalone_cache.try_reserve(1).map_err(|error| {
            Error::Render(format!("standalone gridline cache reservation: {error}").into())
        })?;
        standalone_cache.insert(identity, entry);
    }
    let entry = standalone_cache
        .get_mut(identity)
        .expect("cached standalone grid entry");
    let bounds = target_panel.as_tuple();
    let coords = if grid.is_minor() {
        if entry.minor_coords.is_none() {
            entry.minor_coords = Some(compute_standalone_minor_coords(
                entry,
                &options.minor_ticks,
                horizontal,
                dest_axis_side,
                bounds,
            )?);
        }
        entry.minor_coords.as_deref().expect("cached minor coords")
    } else {
        if entry.major_coords.is_none() {
            entry.major_coords = Some(compute_standalone_major_coords(
                entry,
                horizontal,
                dest_axis_side,
                bounds,
                scope,
            )?);
        }
        entry.major_coords.as_deref().expect("cached major coords")
    };
    emit_cached_coords(lines, horizontal, coords, bounds)?;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "gridline builder shares declarations, sparse inputs, resolved targets, supplier lookup, and lazy numeric binding"
)]
pub(crate) fn build_plot_grid_lines<'a, 'b, 'c>(
    declarations: &[GridLines],
    input_for: impl Fn(usize) -> Option<&'b GridInput>,
    resolved: &[(usize, PreparedGridLineSource)],
    target_axes: &AxisSystemPlan,
    supplier: impl Fn(usize) -> Option<&'c crate::spec::PlotRenderResult>,
    theme: &TextRequestContext<'_, '_>,
    binding: impl Fn() -> Result<NumericBinding<'a>, Error>,
    scope: &FitScope,
) -> std::result::Result<Option<GridPlan>, PlanError> {
    let Some(grid_theme) = target_axes.grid_theme() else {
        return Ok(None);
    };
    let style = crate::theme::axis::stroke_style(grid_theme)?;
    let target_panel = target_axes.projection.panel_box();
    let bounds = target_panel.as_tuple();
    let mut lines: Vec<[Point2D; 2]> = Vec::new();
    let mut standalone_cache: HashMap<&InstanceId, CachedStandaloneGrid> = HashMap::new();

    for &(index, target) in resolved {
        let grid = &declarations[index];
        crate::operation::check()?;
        if !grid.get_axis().get_options().visible {
            continue;
        }
        match target {
            PreparedGridLineSource::SelfAxis { side } => {
                append_self_grid_lines(grid.is_minor(), side, target_axes, bounds, &mut lines)?;
            }
            PreparedGridLineSource::CanvasPlot { source_slot, side } => {
                let measured = supplier(source_slot).ok_or_else(|| {
                    Error::Render("borrowed gridlines source Plot was not measured".into())
                })?;
                append_borrowed_grid_lines(grid, side, measured, target_panel, scope, &mut lines)?;
            }
            PreparedGridLineSource::Standalone => {
                append_standalone_grid_lines(
                    grid,
                    input_for(index),
                    target_panel,
                    theme,
                    &binding,
                    scope,
                    &mut standalone_cache,
                    &mut lines,
                )?;
            }
        }
    }

    if lines.is_empty() {
        Ok(None)
    } else {
        Ok(Some(GridPlan { lines, style }))
    }
}

pub(crate) fn validate_borrowed_axis_source(
    plot: &crate::builder::PlotDescription,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    reference: &AxisRef,
    minor_label: Option<&str>,
    fail: &impl Fn(&str) -> Error,
) -> Result<usize, Error> {
    let (side, secondary) = match reference {
        AxisRef::X => (0, None),
        AxisRef::Y => (1, None),
        AxisRef::Secondary { side, index } => {
            (usize::from(!side.is_horizontal()), Some((*side, *index)))
        }
        AxisRef::Floating(_) => {
            return Err(fail("floating axes are not yet supported"));
        }
    };
    if !plot.coordinates_spec().is_cartesian() {
        return Err(fail(&format!(
            "requires an ordinary Cartesian Plot, not {} coordinates",
            plot.coordinates_spec().kind_name()
        )));
    }
    let route = crate::layout::interior::InteriorRoute::classify(plot.kind());
    if !route.supports_primary_axis_components()
        || (secondary.is_some() && !route.supports_secondary_axis_components())
    {
        return Err(fail(&format!(
            "requires a single-panel Cartesian coordinate Plot, not {:?}",
            plot.kind()
        )));
    }
    let axes = registered
        .axes
        .coordinate()
        .ok_or_else(|| fail("target Plot has no primary coordinate axes"))?;
    if let Some((secondary_side, index)) = secondary {
        validate_borrowed_secondary_axis(
            plot,
            registered,
            axes.categories(side).is_some(),
            secondary_side,
            index,
            minor_label,
            fail,
        )?;
    } else if !registered.component_axis_declared(side) {
        return Err(fail("Drawing has no declared primary axis on this side"));
    } else if let Some(minor_label) = minor_label {
        if !registered.supplies_minor_ticks(side) {
            return Err(fail(&format!(
                "{minor_label} requires enabled minor ticks on a numeric source axis"
            )));
        }
    }
    Ok(side)
}

fn validate_borrowed_secondary_axis(
    plot: &crate::builder::PlotDescription,
    registered: &crate::orchestrator::registration::PlotRegistration<'_>,
    primary_categorical: bool,
    secondary_side: crate::coordinates::AxisSide,
    index: usize,
    minor_label: Option<&str>,
    fail: &impl Fn(&str) -> Error,
) -> Result<(), Error> {
    let reference = AxisRef::secondary(secondary_side, index);
    let decl = plot
        .secondary_axes_spec()
        .iter()
        .filter(|axis| axis.side() == secondary_side)
        .nth(index)
        .ok_or_else(|| {
            fail(&format!(
                "secondary axis {}[{}] does not exist on the source Plot",
                secondary_side.as_str(),
                index
            ))
        })?;
    let effective = plot.effective_secondary_axis_cow(
        decl,
        index,
        registered.scope.numeric_owner.original_facet.as_ref(),
        &registered.scope.local_panel_path(),
    )?;
    let options = effective.get_options();
    if !registered.secondary_has_domain(&reference, &effective) {
        return Err(fail("Drawing secondary axis has no scientific domain"));
    }
    let is_temporal = matches!(
        effective.kind(),
        crate::coordinates::SecondaryAxisKind::Independent
    ) && registered.secondary_temporal.contains_key(&reference);
    if effective.is_converted() && primary_categorical {
        return Err(fail(
            "converted secondary axes require a continuous primary axis",
        ));
    }
    if !is_temporal && options.has_temporal_fields() {
        return Err(fail(
            "temporal axis options require an independent temporal secondary axis",
        ));
    }
    if is_temporal {
        if options.exact_ticks.is_some() || options.inherited_ticks.is_some() {
            return Err(fail(
                "numeric exact ticks cannot be applied to a temporal secondary axis",
            ));
        }
        if options.scale.is_nonlinear() {
            return Err(fail(
                "nonlinear numeric AxisScale cannot be applied to a temporal secondary axis",
            ));
        }
    }
    if let Some(minor_label) = minor_label {
        if is_temporal
            || !registered
                .secondary_ticks(&reference, options)
                .minor_ticks
                .is_enabled()
        {
            return Err(fail(&format!(
                "{minor_label} requires enabled minor ticks on a numeric source axis"
            )));
        }
    }
    Ok(())
}

/// A facet path belongs to the declaring partition, never another mount
/// of the same source. The range contains only actual registered producers.
impl BorrowedAxisTarget {
    pub(crate) fn local_slot(
        plots: &[PlotRegistration<'_>],
        slot: usize,
        siblings: std::ops::Range<usize>,
        path: &crate::layout::PanelPath,
    ) -> Result<usize, Error> {
        match path.steps() {
            [] => Ok(slot),
            [crate::layout::PanelStep::Facet(cell)] if plots[slot].source.has_facets() => {
                cell.require_raw_levels("borrowed axis")?;
                for index in siblings {
                    crate::operation::check()?;
                    if plots[index].scope.inset_partition == plots[slot].scope.inset_partition
                        && plots[index].scope.numeric_owner.original_facet.as_ref() == Some(cell)
                    {
                        return Ok(index);
                    }
                }
                Err(Error::Data(
                    "no occupied facet panel for this original key".into(),
                ))
            }
            _ => Err(Error::Data("non-root panel paths require a Canvas".into())),
        }
    }
}

impl PreparedPlotGridLines {
    /// Select before validating suppliers or suppressing built-in major grids.
    /// Keep the original index even when the destination skips earlier grids.
    pub(crate) fn prepare(
        panels: &mut [PlotRegistration<'_>],
        slot: usize,
        siblings: std::ops::Range<usize>,
        mut deferred: bool,
        mut external: impl FnMut(
            &[PlotRegistration<'_>],
            &crate::layout::PanelPath,
        ) -> Result<usize, Error>,
    ) -> Result<bool, Error> {
        let source = panels[slot].source;
        let mut replace_default = [false; 2];
        let mut sources = Vec::new();
        for (index, grid) in source.grid_lines_spec().iter().enumerate() {
            crate::operation::check()?;
            let registered = &panels[slot];
            let cell = registered
                .scope
                .numeric_owner
                .original_facet
                .as_ref()
                .filter(|_| source.has_facets());
            if source
                .grid_target(index)
                .is_some_and(|target| !target.matches_plot_panel(cell))
            {
                continue;
            }
            let axis = grid.get_axis();
            if !grid.is_minor() {
                replace_default[usize::from(!axis.side().is_horizontal())] = true;
            }
            fit::reserve_growth(&mut sources, 1, "selected Plot GridLines")?;
            let Some(reference) = axis.borrowed_ref() else {
                sources.push((index, PreparedGridLineSource::Standalone));
                continue;
            };
            let prefix = || {
                format!(
                    "GridLines[{index}] Axis::from_panel({:?}, {:?}) at {:?}",
                    reference.path,
                    reference.axis,
                    registered.scope.panel_path()
                )
            };
            let source_slot = if matches!(
                reference.path.steps(),
                [] | [crate::layout::PanelStep::Facet(_)]
            ) {
                BorrowedAxisTarget::local_slot(panels, slot, siblings.clone(), &reference.path)
            } else {
                external(panels, &reference.path)
            }
            .map_err(|error| error.with_prefix(&prefix()))?;
            let supplier = &panels[source_slot];
            let side = validate_borrowed_axis_source(
                supplier.source,
                supplier,
                &reference.axis,
                grid.is_minor().then_some("GridLines::minor"),
                &|message| Error::Data(format!("{}: {message}", prefix()).into()),
            )?;
            let secondary = matches!(reference.axis, AxisRef::Secondary { .. });
            if axis.get_options().visible {
                let policy = &mut panels[source_slot].policy;
                if secondary {
                    policy.request_secondary(&reference.axis)?;
                } else if source_slot != slot {
                    policy.borrowed_axes[side] = true;
                }
            }
            deferred |= source_slot != slot;
            let resolved = if source_slot == slot && !secondary {
                PreparedGridLineSource::SelfAxis { side }
            } else {
                PreparedGridLineSource::CanvasPlot { source_slot, side }
            };
            sources.push((index, resolved));
        }
        panels[slot].policy.replace_default_grid = replace_default;
        panels[slot].policy.grid_lines = Some(Box::new(Self { sources, deferred }));
        Ok(deferred)
    }
}

/// Mounted grid declarations have already been resolved in their Canvas
/// namespace. A standalone partition has no other Plot anchors.
pub(crate) fn validate_local_grid_lines(panels: &mut [PlotRegistration<'_>]) -> Result<(), Error> {
    for slot in 0..panels.len() {
        crate::operation::check()?;
        if panels[slot].policy.grid_lines.is_none()
            && !panels[slot].source.grid_lines_spec().is_empty()
        {
            PreparedPlotGridLines::prepare(panels, slot, 0..panels.len(), false, |_, _| {
                Err(Error::Data("non-root panel paths require a Canvas".into()))
            })?;
        }
    }
    Ok(())
}
