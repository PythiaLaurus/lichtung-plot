//! Frozen inset source-window projection and connector geometry.

use crate::coordinates::{AxisWindow, AxisWindow2D};
use crate::decorations::plan::MeasuredPlotPlan;
use crate::layout::{AxisSide, PixelRect, Projection};
use crate::orchestrator::registration::{PlotOccurrenceId, PlotRegistration};
use crate::orchestrator::root::Root;
use crate::render::backend::Point2D;
use crate::spec::AxisDomain;
use crate::Error;

/// Projected parent-side frame and optional corner connectors for one inset.
pub(crate) struct MeasuredSourceMark {
    pub(crate) frame: Vec<[Point2D; 2]>,
    pub(crate) connectors: Vec<[Point2D; 2]>,
}

fn axis_label(side: usize) -> &'static str {
    if side == 0 {
        "x-axis"
    } else {
        "y-axis"
    }
}

fn projection_range(projection: &Projection, side: usize) -> (f64, f64) {
    if side == 0 {
        projection.x_range()
    } else {
        projection.y_range()
    }
}

fn projection_scale(projection: &Projection, side: usize) -> crate::coordinates::AxisScale {
    if side == 0 {
        projection.x_scale()
    } else {
        projection.y_scale()
    }
}

fn project_parent_value(projection: &Projection, side: usize, value: f64) -> Result<f64, Error> {
    let axis = if side == 0 {
        AxisSide::Bottom
    } else {
        AxisSide::Left
    };
    let projected = projection.try_project_axis(axis, value).map_err(|error| {
        error.with_prefix(&format!(
            "inset source_window {} coordinate {value} cannot be projected in the parent panel",
            axis_label(side)
        ))
    })?;
    if !projected.is_finite() {
        return Err(Error::Data(
            format!(
                "inset source_window {} coordinate {value} projected to a non-finite parent position",
                axis_label(side)
            )
            .into(),
        ));
    }
    Ok(projected)
}

fn explicit_axis_display(
    parent: &PlotRegistration<'_>,
    projection: &Projection,
    domains: [AxisDomain; 2],
    side: usize,
    window: &AxisWindow,
) -> Result<(f64, f64), Error> {
    if domains[side] == AxisDomain::Categorical || projection.category_counts()[side].is_some() {
        return Err(Error::Data(
            format!(
                "inset source_window cannot address the categorical parent {}",
                axis_label(side)
            )
            .into(),
        ));
    }
    let scale = projection_scale(projection, side);
    if scale.is_function() {
        return Err(Error::Data(
            format!(
                "inset source_window cannot project the parent {} through a custom function scale without rerunning parent callbacks",
                axis_label(side)
            )
            .into(),
        ));
    }
    let bounds = [window.lower(), window.upper()];
    if let Some(temporal) = parent.scope.temporal_axes[side].as_ref() {
        if bounds
            .iter()
            .any(|bound| bound.temporal_kind() != Some(temporal.kind))
        {
            return Err(Error::Data(
                format!(
                    "inset source_window {} bounds must match the parent {} axis",
                    axis_label(side),
                    temporal.kind.label()
                )
                .into(),
            ));
        }
        let lower =
            temporal.to_display(bounds[0].exact_temporal().ok_or_else(|| {
                Error::Data("inset source_window bounds are not temporal".into())
            })?)?;
        let upper =
            temporal.to_display(bounds[1].exact_temporal().ok_or_else(|| {
                Error::Data("inset source_window bounds are not temporal".into())
            })?)?;
        if !lower.is_finite() || !upper.is_finite() || lower >= upper {
            return Err(Error::Data(
                format!(
                    "inset source_window {} bounds do not map to finite ascending parent coordinates",
                    axis_label(side)
                )
                .into(),
            ));
        }
        Ok((lower, upper))
    } else {
        let (Some(lower), Some(upper)) = (bounds[0].as_numeric(), bounds[1].as_numeric()) else {
            return Err(Error::Data(
                format!(
                    "inset source_window {} requires numeric bounds for the numeric parent axis",
                    axis_label(side)
                )
                .into(),
            ));
        };
        if !lower.is_finite() || !upper.is_finite() || lower >= upper {
            return Err(Error::Data(
                format!(
                    "inset source_window {} bounds must be finite and strictly ascending",
                    axis_label(side)
                )
                .into(),
            ));
        }
        Ok((lower, upper))
    }
}

fn auto_axis_display(
    parent: &PlotRegistration<'_>,
    child: &PlotRegistration<'_>,
    parent_projection: &Projection,
    child_projection: &Projection,
    parent_domains: [AxisDomain; 2],
    child_domains: [AxisDomain; 2],
    side: usize,
) -> Result<(f64, f64), Error> {
    let label = axis_label(side);
    if parent_domains[side] == AxisDomain::Categorical
        || child_domains[side] == AxisDomain::Categorical
        || parent_projection.category_counts()[side].is_some()
        || child_projection.category_counts()[side].is_some()
    {
        return Err(Error::Data(
            format!(
                "inset connectors without source_window cannot infer categorical {label} correspondence; provide an explicit source_window in parent coordinates or disable connectors"
            )
            .into(),
        ));
    }
    if parent_projection.has_custom_coordinates() || child_projection.has_custom_coordinates() {
        return Err(Error::Data(
            format!(
                "inset connectors without source_window cannot infer {label} correspondence through a custom 2D coordinate transform; provide an explicit source_window in parent coordinates or disable connectors"
            )
            .into(),
        ));
    }
    let parent_scale = projection_scale(parent_projection, side);
    let child_scale = projection_scale(child_projection, side);
    if parent_scale.is_function() || child_scale.is_function() {
        return Err(Error::Data(
            format!(
                "inset connectors without source_window cannot infer {label} correspondence through a custom function scale without rerunning callbacks; provide an explicit source_window in parent coordinates or disable connectors"
            )
            .into(),
        ));
    }
    if parent_scale != child_scale {
        return Err(Error::Data(
            format!(
                "inset connectors without source_window cannot infer {label} coordinate correspondence: parent {} scale differs from child {} scale; provide an explicit source_window in parent coordinates or disable connectors",
                parent_scale.kind_name(),
                child_scale.kind_name()
            )
            .into(),
        ));
    }
    match (
        parent.scope.temporal_axes[side].as_ref(),
        child.scope.temporal_axes[side].as_ref(),
    ) {
        (Some(parent_temporal), Some(child_temporal)) => {
            if parent_temporal.kind != child_temporal.kind {
                return Err(Error::Data(
                    format!(
                        "inset connectors without source_window cannot infer {label} temporal correspondence: parent {} axis differs from child {} axis; provide an explicit source_window in parent coordinates or disable connectors",
                        parent_temporal.kind.label(),
                        child_temporal.kind.label()
                    )
                    .into(),
                ));
            }
            let (child_lower_raw, child_upper_raw) =
                child_temporal.effective_bounds(projection_range(child_projection, side));
            let lower = parent_temporal.to_display(child_lower_raw)?;
            let upper = parent_temporal.to_display(child_upper_raw)?;
            if !lower.is_finite() || !upper.is_finite() || lower >= upper {
                return Err(Error::Data(
                    format!(
                        "inset connectors without source_window cannot map the child {label} window to the parent temporal axis"
                    )
                    .into(),
                ));
            }
            Ok((lower, upper))
        }
        (None, None) => {
            let (lower, upper) = projection_range(child_projection, side);
            if !lower.is_finite() || !upper.is_finite() || lower >= upper {
                return Err(Error::Data(
                    format!(
                        "inset connectors without source_window requires a finite ascending child {label} window"
                    )
                    .into(),
                ));
            }
            Ok((lower, upper))
        }
        _ => Err(Error::Data(
            format!(
                "inset connectors without source_window cannot infer {label} coordinate correspondence: parent and child axis kinds differ; provide an explicit source_window in parent coordinates or disable connectors"
            )
            .into(),
        )),
    }
}

fn parent_panel_has_projected_axes(registered: &PlotRegistration<'_>) -> bool {
    registered.axes.coordinate().is_some()
}

fn gap_rectangles(projection: &Projection) -> Vec<(f64, f64, f64, f64)> {
    let area = projection.panel_box();
    let mut gaps = Vec::new();
    for &(lower, upper) in projection.x_gap_fractions() {
        let (lower, upper) = if projection.x_reversed() {
            (1.0 - upper, 1.0 - lower)
        } else {
            (lower, upper)
        };
        let x0 = area.x0 + lower * area.width();
        let x1 = area.x0 + upper * area.width();
        if x1 > x0 {
            gaps.push((x0, x1, area.y0, area.y1));
        }
    }
    for &(lower, upper) in projection.y_gap_fractions() {
        let (lower, upper) = if projection.y_reversed() {
            (1.0 - upper, 1.0 - lower)
        } else {
            (lower, upper)
        };
        let y0 = area.y0 + lower * area.height();
        let y1 = area.y0 + upper * area.height();
        if y1 > y0 {
            gaps.push((area.x0, area.x1, y0, y1));
        }
    }
    gaps
}

fn split_segment_by_gaps(
    start: Point2D,
    end: Point2D,
    gaps: &[(f64, f64, f64, f64)],
) -> Vec<[Point2D; 2]> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let mut kept = vec![(0.0_f64, 1.0_f64)];
    for &(x0, x1, y0, y1) in gaps {
        let mut enter = 0.0_f64;
        let mut exit = 1.0_f64;
        let mut hit = true;
        for (origin, delta, lower, upper) in [(start.x, dx, x0, x1), (start.y, dy, y0, y1)] {
            if delta == 0.0 {
                if origin < lower || origin > upper {
                    hit = false;
                    break;
                }
            } else {
                let mut a = (lower - origin) / delta;
                let mut b = (upper - origin) / delta;
                if a > b {
                    std::mem::swap(&mut a, &mut b);
                }
                enter = enter.max(a);
                exit = exit.min(b);
                if enter > exit {
                    hit = false;
                    break;
                }
            }
        }
        if !hit {
            continue;
        }
        let cut_start = enter.clamp(0.0, 1.0);
        let cut_end = exit.clamp(0.0, 1.0);
        if cut_end <= cut_start {
            continue;
        }
        let mut next = Vec::new();
        for (a, b) in kept {
            if cut_end <= a || cut_start >= b {
                next.push((a, b));
            } else {
                if cut_start > a {
                    next.push((a, cut_start));
                }
                if cut_end < b {
                    next.push((cut_end, b));
                }
            }
        }
        kept = next;
    }
    kept.into_iter()
        .filter_map(|(a, b)| {
            if b - a <= 1e-12 {
                return None;
            }
            Some([
                Point2D::new(start.x + dx * a, start.y + dy * a),
                Point2D::new(start.x + dx * b, start.y + dy * b),
            ])
        })
        .collect()
}

fn split_all(
    segments: impl IntoIterator<Item = (Point2D, Point2D)>,
    gaps: &[(f64, f64, f64, f64)],
) -> Vec<[Point2D; 2]> {
    let mut out = Vec::new();
    for (start, end) in segments {
        out.extend(split_segment_by_gaps(start, end, gaps));
    }
    out
}

#[derive(Clone, Copy)]
pub(crate) struct AxisFrame<'a> {
    pub(crate) projection: &'a Projection,
    pub(crate) domains: [AxisDomain; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct SourceRequest<'a> {
    pub(crate) source_window: Option<&'a AxisWindow2D>,
    pub(crate) connectors: bool,
}

fn measure_source_rect(
    parent: &PlotRegistration<'_>,
    child: &PlotRegistration<'_>,
    parent_frame: AxisFrame<'_>,
    child_frame: AxisFrame<'_>,
    request: SourceRequest<'_>,
) -> Result<(PixelRect, bool), Error> {
    let parent_projection = parent_frame.projection;
    let child_projection = child_frame.projection;
    let parent_domains = parent_frame.domains;
    let child_domains = child_frame.domains;
    let source_window = request.source_window;
    let connectors = request.connectors;
    if !parent_panel_has_projected_axes(parent) {
        return Err(Error::Data(
            "inset source_window requires a projected parent scientific coordinate axis".into(),
        ));
    }
    if parent_projection.has_custom_coordinates() {
        return Err(Error::Data(
            "inset source_window cannot project through a custom 2D coordinate transform".into(),
        ));
    }
    for side in 0..2 {
        if projection_scale(parent_projection, side).is_function() {
            return Err(Error::Data(
                format!(
                    "inset source_window cannot project the parent {} through a custom function scale without rerunning parent callbacks",
                    axis_label(side)
                )
                .into(),
            ));
        }
    }
    let (x_lower, x_upper, y_lower, y_upper) = if let Some(window) = source_window {
        let (x_lower, x_upper) =
            explicit_axis_display(parent, parent_projection, parent_domains, 0, window.get_x())?;
        let (y_lower, y_upper) =
            explicit_axis_display(parent, parent_projection, parent_domains, 1, window.get_y())?;
        (x_lower, x_upper, y_lower, y_upper)
    } else {
        if !parent_panel_has_projected_axes(child) {
            return Err(Error::Data(
                "inset connectors without source_window require a projected child coordinate axis; provide an explicit source_window in parent coordinates or disable connectors".into(),
            ));
        }
        let (x_lower, x_upper) = auto_axis_display(
            parent,
            child,
            parent_projection,
            child_projection,
            parent_domains,
            child_domains,
            0,
        )?;
        let (y_lower, y_upper) = auto_axis_display(
            parent,
            child,
            parent_projection,
            child_projection,
            parent_domains,
            child_domains,
            1,
        )?;
        (x_lower, x_upper, y_lower, y_upper)
    };
    let projected_x = [
        project_parent_value(parent_projection, 0, x_lower)?,
        project_parent_value(parent_projection, 0, x_upper)?,
    ];
    let projected_y = [
        project_parent_value(parent_projection, 1, y_lower)?,
        project_parent_value(parent_projection, 1, y_upper)?,
    ];
    let x0 = projected_x[0].min(projected_x[1]);
    let x1 = projected_x[0].max(projected_x[1]);
    let y0 = projected_y[0].min(projected_y[1]);
    let y1 = projected_y[0].max(projected_y[1]);
    if !x0.is_finite()
        || !x1.is_finite()
        || !y0.is_finite()
        || !y1.is_finite()
        || x1 <= x0
        || y1 <= y0
    {
        return Err(Error::Data(
            "inset source_window projects to an empty parent frame".into(),
        ));
    }
    Ok((PixelRect::new(x0, x1, y0, y1), connectors))
}

pub(crate) fn measure_source_mark(
    root: &Root<'_>,
    parent_id: &PlotOccurrenceId,
    parent_frame: AxisFrame<'_>,
    request: SourceRequest<'_>,
    child_plot: &MeasuredPlotPlan,
    child_outer: PixelRect,
) -> Result<Option<MeasuredSourceMark>, Error> {
    if request.source_window.is_none() && !request.connectors {
        return Ok(None);
    }
    let parent = root.plot(parent_id)?;
    let child = root.plot(&child_plot.plot_id)?;
    let child_projection = &child_plot.result.layout.projection;
    let child_domains = [child_plot.result.x_domain, child_plot.result.y_domain];
    let (source_rect, draw_connectors) = measure_source_rect(
        parent,
        child,
        parent_frame,
        AxisFrame {
            projection: child_projection,
            domains: child_domains,
        },
        request,
    )?;
    let gaps = gap_rectangles(parent_frame.projection);
    let frame = split_all(
        [
            (
                Point2D::new(source_rect.x0, source_rect.y1),
                Point2D::new(source_rect.x1, source_rect.y1),
            ),
            (
                Point2D::new(source_rect.x0, source_rect.y0),
                Point2D::new(source_rect.x1, source_rect.y0),
            ),
            (
                Point2D::new(source_rect.x0, source_rect.y0),
                Point2D::new(source_rect.x0, source_rect.y1),
            ),
            (
                Point2D::new(source_rect.x1, source_rect.y0),
                Point2D::new(source_rect.x1, source_rect.y1),
            ),
        ],
        &gaps,
    );
    let connectors = if draw_connectors {
        let source_corners = [
            Point2D::new(source_rect.x0, source_rect.y1),
            Point2D::new(source_rect.x1, source_rect.y1),
            Point2D::new(source_rect.x1, source_rect.y0),
            Point2D::new(source_rect.x0, source_rect.y0),
        ];
        let child_corners = [
            Point2D::new(child_outer.x0, child_outer.y1),
            Point2D::new(child_outer.x1, child_outer.y1),
            Point2D::new(child_outer.x1, child_outer.y0),
            Point2D::new(child_outer.x0, child_outer.y0),
        ];
        split_all(source_corners.into_iter().zip(child_corners), &gaps)
    } else {
        Vec::new()
    };
    Ok(Some(MeasuredSourceMark { frame, connectors }))
}
