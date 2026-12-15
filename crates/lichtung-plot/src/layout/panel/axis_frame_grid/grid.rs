//! Plot-attached [`crate::coordinates::GridLines`] resolution and geometry.

use super::{Axis, AxisSide, AxisSystemPlan, GridPlan, Projection};
use crate::coordinates::AxisSource;
use crate::layout::fit::{self, FitScope, PlanError};
use crate::layout::panel::cells;
use crate::layout::panel::projection::axis_quanta;
use crate::numeric::source::{AxisNumericPhase, NumericBinding};
use crate::orchestrator::root::PreparedGridLineSource;
use crate::render::backend::Point2D;
use crate::text::TextRequestContext;
use crate::Error;

struct CachedStandaloneLattice<'a> {
    source: &'a AxisSource,
    range: (f64, f64),
    projection: Projection,
    major: crate::layout::NumericTickPlan,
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

fn select_standalone_major_positions<'a>(
    source: &AxisSource,
    projection: &Projection,
    range: (f64, f64),
    theme: &TextRequestContext<'_, '_>,
    binding: &impl Fn() -> Result<NumericBinding<'a>, Error>,
    scope: &FitScope,
) -> std::result::Result<crate::layout::NumericTickPlan, PlanError> {
    let side = source.orientation();
    let spec = source.standalone_spec();
    if let Some(raw) = spec.exact_ticks.as_deref() {
        let axis_name = match side {
            AxisSide::Bottom => "x-axis",
            AxisSide::Left => "y-axis",
        };
        Axis::validate_exact_ticks(
            &crate::orchestrator::registration::ExactTicksRef { raw, log10: false },
            range,
            axis_name,
        )?;
        let ticks = crate::data::source::collect_source(
            raw.iter()
                .map(|tick| Ok(crate::layout::DisplayTick::new(tick.position, ""))),
        )?;
        return Ok(crate::layout::NumericTickPlan {
            ticks,
            source: crate::layout::TickSource::EXACT,
            numeric: None,
            unlabelled: None,
            temporal_context: None,
        });
    }
    let parallel_span = if source.side.is_horizontal() {
        projection.panel_box().width()
    } else {
        projection.panel_box().height()
    };
    let limits = projection.axis_mapping(side).scaled_range;
    let request = source.numeric_request(
        binding()?,
        range,
        limits,
        AxisNumericPhase::Positions {
            parallel_span,
            capture_operands: false,
        },
    );
    crate::layout::NumericTickPlan::measure_selected_source(
        range,
        spec.generation.clone(),
        crate::layout::panel::TickCoordinates::Data,
        projection,
        side,
        theme,
        Some(&request),
        scope,
        None,
    )
}

fn append_self_grid_lines(
    source: &AxisSource,
    side: usize,
    target_axes: &AxisSystemPlan,
    bounds: (f64, f64, f64, f64),
    lines: &mut Vec<[Point2D; 2]>,
) -> Result<(), Error> {
    let horizontal = side == 0;
    let frozen = target_axes.frozen_axis(side);
    if source.minor_only {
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

fn append_borrowed_grid_lines(
    source: &AxisSource,
    side: usize,
    measured: &crate::spec::PlotRenderResult,
    target_panel: crate::layout::PixelRect,
    scope: &FitScope,
    lines: &mut Vec<[Point2D; 2]>,
) -> std::result::Result<(), PlanError> {
    let bounds = target_panel.as_tuple();
    let (x0, x1, y0, y1) = bounds;
    let horizontal = source.side.is_horizontal();
    let dest_axis_side = source.orientation();
    let source_axis_side = if side == 0 {
        AxisSide::Bottom
    } else {
        AxisSide::Left
    };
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
    let source_axis = if side == 0 {
        &source_layout.x_axis
    } else {
        &source_layout.y_axis
    };
    if source.minor_only {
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
                tick,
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

fn append_standalone_grid_lines<'s, 'a>(
    source: &'s AxisSource,
    target_panel: crate::layout::PixelRect,
    theme: &TextRequestContext<'_, '_>,
    binding: &impl Fn() -> Result<NumericBinding<'a>, Error>,
    scope: &FitScope,
    standalone_cache: &mut Vec<CachedStandaloneLattice<'s>>,
    lines: &mut Vec<[Point2D; 2]>,
) -> std::result::Result<(), PlanError> {
    let bounds = target_panel.as_tuple();
    let (x0, x1, y0, y1) = bounds;
    let horizontal = source.side.is_horizontal();
    let dest_axis_side = source.orientation();
    let entry_idx = if let Some(idx) = standalone_cache
        .iter()
        .position(|entry| entry.source.same_standalone_major_source(source))
    {
        idx
    } else {
        let range = source.range()?;
        let projection = source.projection(target_panel, range)?;
        let major =
            select_standalone_major_positions(source, &projection, range, theme, binding, scope)?;
        let idx = standalone_cache.len();
        if standalone_cache.len() == standalone_cache.capacity() {
            let additional = standalone_cache.capacity().max(4);
            fit::reserve(standalone_cache, additional, "standalone gridline cache")?;
        }
        standalone_cache.push(CachedStandaloneLattice {
            source,
            range,
            projection,
            major,
        });
        idx
    };
    let entry = &standalone_cache[entry_idx];
    if source.minor_only {
        let spec = source.standalone_spec();
        let mapping = entry.projection.axis_mapping(dest_axis_side);
        let major_pos = crate::data::source::collect_source(
            entry.major.ticks.iter().map(|tick| Ok(tick.position)),
        )?;
        let generated =
            spec.minor_ticks
                .generate(&major_pos, entry.range, mapping.scale, mapping.breaks)?;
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
            push_grid_line(lines, horizontal, coord, bounds)?;
        }
    } else {
        let (start, end) = if horizontal { (x0, x1) } else { (y0, y1) };
        let (origin, span) = axis_quanta(start, end)?;
        for (index, tick) in entry.major.ticks.iter().enumerate() {
            crate::operation::check()?;
            let coord = cells::project_major_center(
                tick,
                index,
                entry.major.source,
                &entry.projection,
                dest_axis_side,
                origin,
                span,
                None,
                scope,
            )?;
            push_grid_line(lines, horizontal, coord, bounds)?;
        }
    }
    Ok(())
}

pub(crate) fn build_plot_grid_lines<'a>(
    sources: &[AxisSource],
    resolved: &[PreparedGridLineSource],
    target_axes: &AxisSystemPlan,
    supplier: impl Fn(usize) -> Option<&'a crate::spec::PlotRenderResult>,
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
    let mut standalone_cache: Vec<CachedStandaloneLattice<'_>> = Vec::new();

    for (source, target) in sources.iter().zip(resolved) {
        crate::operation::check()?;
        if !source.visible {
            continue;
        }
        match *target {
            PreparedGridLineSource::SelfAxis { side } => {
                append_self_grid_lines(source, side, target_axes, bounds, &mut lines)?;
            }
            PreparedGridLineSource::CanvasPlot { source_index, side } => {
                let measured = supplier(source_index).ok_or_else(|| {
                    Error::Render("borrowed gridlines source Plot was not measured".into())
                })?;
                append_borrowed_grid_lines(
                    source,
                    side,
                    measured,
                    target_panel,
                    scope,
                    &mut lines,
                )?;
            }
            PreparedGridLineSource::Standalone => {
                append_standalone_grid_lines(
                    source,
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

pub(crate) fn validate_standalone_plot_grid_lines(
    source: &crate::builder::PlotDescription,
    panels: &mut [crate::orchestrator::registration::PlotRegistration<'_>],
) -> Result<(), Error> {
    let grid_sources = source.grid_line_sources_spec();
    if grid_sources.is_empty() {
        return Ok(());
    }
    let registered = panels
        .first_mut()
        .ok_or_else(|| Error::Render("standalone Plot has no prepared registration".into()))?;
    let mut replace_default = [false; 2];
    for (index, grid_source) in grid_sources.iter().enumerate() {
        crate::operation::check()?;
        let dir = usize::from(!grid_source.side.is_horizontal());
        if !grid_source.minor_only {
            replace_default[dir] = true;
        }
        let Some(reference) = grid_source.borrowed_ref() else {
            continue;
        };
        let prefix = || {
            format!(
                "GridLines[{index}] Axis::from_panel({:?}, {:?})",
                reference.path, reference.axis
            )
        };
        let fail = |message: &str| Error::Data(format!("{}: {message}", prefix()).into());
        if !reference.path.steps().is_empty() {
            return Err(fail("non-root panel paths require a Canvas"));
        }
        let side = match &reference.axis {
            crate::coordinates::AxisRef::X => 0,
            crate::coordinates::AxisRef::Y => 1,
            crate::coordinates::AxisRef::Secondary { .. } => {
                return Err(fail("secondary axes are not yet supported"));
            }
            crate::coordinates::AxisRef::Floating(_) => {
                return Err(fail("floating axes are not yet supported"));
            }
        };
        let axes = registered
            .axes
            .coordinate()
            .ok_or_else(|| fail("target Plot has no primary coordinate axes"))?;
        if axes.categories(side).is_some() {
            return Err(fail("categorical source axes are not yet supported"));
        }
        if axes.sources()[side].temporal.is_some() {
            return Err(fail("temporal source axes are not yet supported"));
        }
        if grid_source.minor_only {
            let (spec, _) = registered.effective_ticks(side);
            if !spec.minor_ticks.is_enabled() {
                return Err(fail(
                    "GridLines::minor requires enabled minor ticks on the source axis",
                ));
            }
        }
    }
    registered.policy.replace_default_grid = replace_default;
    Ok(())
}
