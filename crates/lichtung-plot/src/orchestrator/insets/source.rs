//! Frozen inset source-window projection and connector geometry.

use crate::coordinates::{AxisInterval, AxisScale, AxisWindow, AxisWindow2D};
use crate::decorations::plan::MeasuredPlotPlan;
use crate::layout::{AxisSide, PixelRect, Projection};
use crate::orchestrator::layers::clip_segment;
use crate::orchestrator::registration::PlotRegistration;
use crate::orchestrator::root::Root;
use crate::render::backend::Point2D;
use crate::spec::{AxisDomain, PlotKind};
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

fn projection_scale(projection: &Projection, side: usize) -> AxisScale {
    if side == 0 {
        projection.x_scale()
    } else {
        projection.y_scale()
    }
}

fn prelogged_forest(registered: &PlotRegistration<'_>, side: usize) -> bool {
    side == 0
        && registered.source.kind() == PlotKind::Forest
        && registered.source.axis_scale_spec() == AxisScale::Log10
}

fn effective_scale(
    registered: &PlotRegistration<'_>,
    projection: &Projection,
    side: usize,
) -> AxisScale {
    if prelogged_forest(registered, side) {
        AxisScale::Log10
    } else {
        projection_scale(projection, side)
    }
}

fn explicit_parent_input(
    registered: &PlotRegistration<'_>,
    side: usize,
    value: f64,
) -> Result<f64, Error> {
    if prelogged_forest(registered, side) {
        crate::numeric::log10(value).map_err(|error| {
            Error::Data(
                format!(
                    "inset source_window {} coordinate {value} cannot be projected: {error}",
                    axis_label(side)
                )
                .into(),
            )
        })
    } else {
        Ok(value)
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
    side: usize,
    window: &AxisWindow,
) -> Result<(f64, f64), Error> {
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
        let (lower, upper) = if let [Some(lo), Some(hi)] = window.units() {
            let to = parent.source.payload.axes[side]
                .effective_unit()
                .ok_or_else(|| {
                    Error::Data(
                        format!(
                            "inset source_window {} quantities require a measured parent axis",
                            axis_label(side)
                        )
                        .into(),
                    )
                })?;
            (
                lo.converter_to(to)?.convert(lower)?,
                hi.converter_to(to)?.convert(upper)?,
            )
        } else {
            (lower, upper)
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
    child_domains: [AxisDomain; 2],
    side: usize,
) -> Result<(f64, f64), Error> {
    let label = axis_label(side);
    if child_domains[side] == AxisDomain::Categorical
        || child_projection.category_counts()[side].is_some()
    {
        return Err(Error::Data(
            format!(
                "inset connectors without source_window cannot infer categorical {label} correspondence; provide an explicit source_window in parent coordinates or disable connectors"
            )
            .into(),
        ));
    }
    let parent_scale = effective_scale(parent, parent_projection, side);
    let child_scale = effective_scale(child, child_projection, side);
    if prelogged_forest(parent, side) != prelogged_forest(child, side)
        || parent_scale != child_scale
    {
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
            let range = projection_range(child_projection, side);
            let (lower,upper) = match (child.source.payload.axes[side].effective_unit(),parent.source.payload.axes[side].effective_unit()) {
                (None, None) => range,
                (Some(from), Some(to)) if from.same_representation(to) => range,
                (Some(from), Some(to)) if !prelogged_forest(child,side) => from.converter_to(to)?.convert_interval(range)?,
                _ => return Err(Error::Data(format!("inset connectors cannot infer {label} physical correspondence; provide an explicit source_window in parent coordinates").into())),
            };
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

pub(crate) fn canvas_breaks(
    projection: &Projection,
) -> Result<(Vec<AxisInterval>, Vec<AxisInterval>), Error> {
    let mut x_breaks = Vec::new();
    let mut y_breaks = Vec::new();
    crate::data::source::reserve_source(&mut x_breaks, projection.x_gap_fractions().len())?;
    crate::data::source::reserve_source(&mut y_breaks, projection.y_gap_fractions().len())?;
    for (side, breaks) in [
        (AxisSide::Bottom, &mut x_breaks),
        (AxisSide::Left, &mut y_breaks),
    ] {
        for (first, second) in projection.axis_scaled_gaps(side) {
            crate::operation::check()?;
            let first = projection.try_project_scaled_axis(side, first)?;
            let second = projection.try_project_scaled_axis(side, second)?;
            let lower = first.min(second);
            let upper = first.max(second);
            if lower < upper {
                if breaks.len() == breaks.capacity() {
                    crate::data::source::reserve_source(breaks, 1)?;
                }
                breaks.push(AxisInterval::open(lower, upper)?);
            }
        }
    }
    Ok((x_breaks, y_breaks))
}

fn split_segments(
    segments: impl IntoIterator<Item = (Point2D, Point2D)>,
    clip: PixelRect,
    x_breaks: &[AxisInterval],
    y_breaks: &[AxisInterval],
) -> Result<Vec<[Point2D; 2]>, Error> {
    let ranges = [(clip.x0, clip.x1), (clip.y0, clip.y1)];
    let mut out = Vec::new();
    for (start, end) in segments {
        crate::operation::check()?;
        let Some([p0, p1]) = clip_segment([(start.x, start.y), (end.x, end.y)], ranges)? else {
            continue;
        };
        let pieces =
            crate::coordinates::scale::split_segment_by_breaks(p0, p1, x_breaks, y_breaks)?;
        crate::layout::fit::reserve_growth(&mut out, pieces.len(), "inset source segments")?;
        for piece in pieces {
            crate::operation::check()?;
            out.push([
                Point2D::new(piece.points[0].0, piece.points[0].1),
                Point2D::new(piece.points[1].0, piece.points[1].1),
            ]);
        }
    }
    Ok(out)
}

pub(super) fn measure_source_mark(
    root: &Root<'_>,
    parent_plot: &MeasuredPlotPlan,
    region: Option<super::NativeRegion>,
    source_window: Option<&AxisWindow2D>,
    connectors: bool,
    child_plot: Option<&MeasuredPlotPlan>,
    child_outer: PixelRect,
) -> Result<Option<MeasuredSourceMark>, Error> {
    if source_window.is_none() && !connectors {
        return Ok(None);
    }
    crate::operation::check()?;
    let (parent_projection, PixelRect { x0, x1, y0, y1 }) =
        project_source_window(root, parent_plot, region, source_window, child_plot)?;
    let (x_breaks, y_breaks) = canvas_breaks(parent_projection)?;
    let clip = parent_projection.panel_box();
    let frame = split_segments(
        [
            (Point2D::new(x0, y1), Point2D::new(x1, y1)),
            (Point2D::new(x0, y0), Point2D::new(x1, y0)),
            (Point2D::new(x0, y0), Point2D::new(x0, y1)),
            (Point2D::new(x1, y0), Point2D::new(x1, y1)),
        ],
        clip,
        &x_breaks,
        &y_breaks,
    )?;
    let connectors = if connectors {
        let source_corners = [
            Point2D::new(x0, y1),
            Point2D::new(x1, y1),
            Point2D::new(x1, y0),
            Point2D::new(x0, y0),
        ];
        let child_corners = [
            Point2D::new(child_outer.x0, child_outer.y1),
            Point2D::new(child_outer.x1, child_outer.y1),
            Point2D::new(child_outer.x1, child_outer.y0),
            Point2D::new(child_outer.x0, child_outer.y0),
        ];
        split_segments(
            source_corners.into_iter().zip(child_corners),
            clip,
            &x_breaks,
            &y_breaks,
        )?
    } else {
        Vec::new()
    };
    Ok(Some(MeasuredSourceMark { frame, connectors }))
}

/// Shared by inset indicators and Canvas zoom relations. Resolve exact
/// temporal operands and scale correspondence against the winning plans.
#[expect(
    clippy::too_many_lines,
    reason = "parent and child projection validation share one coordinate contract"
)]
fn project_source_window<'a>(
    root: &Root<'_>,
    parent_plot: &'a MeasuredPlotPlan,
    region: Option<super::NativeRegion>,
    source_window: Option<&AxisWindow2D>,
    child_plot: Option<&MeasuredPlotPlan>,
) -> Result<(&'a Projection, PixelRect), Error> {
    let parent = root.plot(&parent_plot.plot_id)?;
    let (parent_projection, parent_domains) = if let Some(region) = region {
        (region.projection(parent_plot)?, [AxisDomain::Continuous; 2])
    } else {
        (
            &parent_plot.result.layout.projection,
            [parent_plot.result.x_domain, parent_plot.result.y_domain],
        )
    };
    if region.is_none() && parent.axes.coordinate().is_none() {
        return Err(Error::Data(
            "inset source_window requires a projected parent scientific coordinate axis".into(),
        ));
    }
    if parent_projection.has_custom_coordinates() {
        return Err(Error::Data(
            if source_window.is_some() {
                "inset source_window cannot project through a custom 2D coordinate transform"
            } else {
                "inset connectors without source_window cannot infer coordinate correspondence through a custom 2D coordinate transform; provide an explicit source_window in parent coordinates or disable connectors"
            }
            .into(),
        ));
    }
    for (side, domain) in parent_domains.into_iter().enumerate() {
        let label = axis_label(side);
        if domain == AxisDomain::Categorical || parent_projection.category_counts()[side].is_some()
        {
            return Err(Error::Data(
                if source_window.is_some() {
                    format!("inset source_window cannot address the categorical parent {label}")
                } else {
                    format!(
                        "inset connectors without source_window cannot infer categorical {label} correspondence; provide an explicit source_window in parent coordinates or disable connectors"
                    )
                }
                .into(),
            ));
        }
        if projection_scale(parent_projection, side).is_function() {
            return Err(Error::Data(
                if source_window.is_some() {
                    format!(
                        "inset source_window cannot project the parent {label} through a custom function scale without rerunning parent callbacks"
                    )
                } else {
                    format!(
                        "inset connectors without source_window cannot infer {label} correspondence through a custom function scale without rerunning callbacks; provide an explicit source_window in parent coordinates or disable connectors"
                    )
                }
                .into(),
            ));
        }
    }
    let (x_lower, x_upper, y_lower, y_upper) = if let Some(window) = source_window {
        let (x_lower, x_upper) = explicit_axis_display(parent, 0, window.get_x())?;
        let (y_lower, y_upper) = explicit_axis_display(parent, 1, window.get_y())?;
        (
            explicit_parent_input(parent, 0, x_lower)?,
            explicit_parent_input(parent, 0, x_upper)?,
            explicit_parent_input(parent, 1, y_lower)?,
            explicit_parent_input(parent, 1, y_upper)?,
        )
    } else {
        let Some(child_plot) = child_plot else {
            return Err(Error::Data("inset connectors cannot infer a unique facet window; provide an explicit source_window in parent coordinates or disable connectors".into()));
        };
        let child = root.plot(&child_plot.plot_id)?;
        let child_projection = &child_plot.result.layout.projection;
        let child_domains = [child_plot.result.x_domain, child_plot.result.y_domain];
        if !child.source.is_single_scientific_area() || child.axes.coordinate().is_none() {
            return Err(Error::Data(
                "inset connectors without source_window require a unique projected child axis pair; provide an explicit source_window in parent coordinates or disable connectors".into(),
            ));
        }
        if child_projection.has_custom_coordinates() {
            return Err(Error::Data(
                "inset connectors without source_window cannot infer coordinate correspondence through a custom 2D coordinate transform; provide an explicit source_window in parent coordinates or disable connectors".into(),
            ));
        }
        for side in 0..2 {
            if projection_scale(child_projection, side).is_function() {
                return Err(Error::Data(
                    format!(
                        "inset connectors without source_window cannot infer {} correspondence through a custom function scale without rerunning callbacks; provide an explicit source_window in parent coordinates or disable connectors",
                        axis_label(side)
                    )
                    .into(),
                ));
            }
        }
        let (x_lower, x_upper) = auto_axis_display(
            parent,
            child,
            parent_projection,
            child_projection,
            child_domains,
            0,
        )?;
        let (y_lower, y_upper) = auto_axis_display(
            parent,
            child,
            parent_projection,
            child_projection,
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
    Ok((parent_projection, PixelRect::new(x0, x1, y0, y1)))
}

pub(crate) fn zoom_window(
    root: &Root<'_>,
    parent: &MeasuredPlotPlan,
    child: &MeasuredPlotPlan,
    window: Option<&AxisWindow2D>,
) -> crate::Result<PixelRect> {
    project_source_window(root, parent, None, window, Some(child)).map(|(_, rect)| rect)
}
