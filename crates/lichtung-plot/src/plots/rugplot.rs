//! Standalone one-dimensional marginal rugplot implementation.

#![expect(
    clippy::cast_precision_loss,
    reason = "validated row and category counts are converted to bounded plotting coordinates"
)]

use super::ticks::{self, axis_spec, base_line_style, TickMarks};
use crate::builder::PlotDescription;
use crate::coordinates::AxisSide;
use crate::data::category::CategoryKey;
use crate::data::PlotData;
use crate::elements::ElementRole;
use crate::input::PlotInput;
use crate::layout::interior::MeasuredCoordinateMarks;
use crate::render::backend::Point2D;
use crate::spec::{PlotMeasureContext, RugBaseline};
use crate::Error;

#[derive(Debug)]
pub(crate) struct PreparedRugplot {
    pub(crate) ticks: TickMarks,
    side: AxisSide,
    baseline: RugBaseline,
    pub(crate) ranges: [Option<(f64, f64)>; 2],
}

fn validate_scale_domain(
    scale: &crate::coordinates::AxisScale,
    value: f64,
    role: &str,
) -> Result<(), Error> {
    scale
        .forward(value)
        .map_err(|err| Error::Data(format!("rugplot {role}: {err}").into()))?;
    Ok(())
}

pub(crate) fn value_axis_index(side: AxisSide) -> usize {
    match side {
        AxisSide::Bottom | AxisSide::Top => 0,
        AxisSide::Left | AxisSide::Right => 1,
    }
}

/// Exchange low edges with low edges and high edges with high edges.
pub(crate) fn physical_side(chart: &PlotDescription) -> AxisSide {
    let side = chart.rug_side_spec();
    let edges = match side {
        AxisSide::Bottom | AxisSide::Left => [AxisSide::Bottom, AxisSide::Left],
        AxisSide::Top | AxisSide::Right => [AxisSide::Top, AxisSide::Right],
    };
    chart.payload.axis_order.pair(edges)[value_axis_index(side)]
}

pub(crate) fn validate_rug_length(
    length: Option<&crate::theme::RelativeSpacing>,
) -> Result<(), Error> {
    if let Some(spacing) = length {
        validate_fraction(spacing.as_f64())?;
    }
    Ok(())
}

fn validate_fraction(fraction: f64) -> Result<(), Error> {
    if !(0.0..=1.0).contains(&fraction) {
        return Err(Error::Data(
            format!("rugplot length must be within [0, 1], got {fraction}").into(),
        ));
    }
    Ok(())
}

type PreparedRugplotResult = (PreparedRugplot, [Option<Vec<String>>; 2], Vec<CategoryKey>);

impl PreparedRugplot {
    pub(crate) fn new(
        chart: &PlotDescription,
        data: PlotData<'_, '_>,
        facet_conditions: Option<&[String]>,
    ) -> Result<PreparedRugplotResult, Error> {
        data.validate_row_source()?;
        let PlotInput::Rugplot { values, .. } = chart.input_ref() else {
            return Err(Error::Render("rugplot: mismatched plot input".into()));
        };
        let side = physical_side(chart);
        let baseline = chart.rug_baseline_spec();
        baseline.validate()?;
        validate_rug_length(chart.rug_length_spec())?;

        let count = data.height();
        if count == 0 {
            return Err(Error::Data("rugplot: no rows".into()));
        }
        crate::geometry::validate_rug_count(count)?;

        let value_side = value_axis_index(side);
        let perp_side = 1 - value_side;
        if let RugBaseline::Coordinate(coord) = baseline {
            validate_scale_domain(&axis_spec(chart, perp_side).scale, coord, "baseline")?;
        }

        let ticks = ticks::prepare(
            chart,
            data,
            values,
            value_side,
            facet_conditions,
            "rugplot value",
        )?;
        let mut ranges = [None, None];
        ranges[value_side] = ticks.range;
        if let RugBaseline::Coordinate(coord) = baseline {
            ranges[perp_side] = Some((coord, coord));
        }
        let mut cat_pair = [None, None];
        cat_pair[value_side] = ticks.categories;

        Ok((
            Self {
                ticks: ticks.marks,
                side,
                baseline,
                ranges,
            },
            cat_pair,
            ticks.hues,
        ))
    }
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let prepared = registered
        .map(|registered| registered.family.as_ref())
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Rugplot(marks) => Some(marks),
            _ => None,
        })
        .ok_or_else(|| Error::Render("Rugplot intrinsic requires root-prepared marks".into()))?;
    let count = prepared.ticks.primary_mark_count();
    if count == 0 {
        return Err(Error::Render(
            "Rugplot has no retained primary marks".into(),
        ));
    }
    let stroke_w = crate::render::geometry::line_ink_width(&base_line_style(theme, None))?;
    let reg = registered.expect("prepared Rugplot occurrence");
    let raw_windows = reg.raw_windows();
    let value_side = value_axis_index(prepared.side);

    let min_x = if value_side == 0 {
        if let Some(cats) = reg.axes.groups(0) {
            let n = cats.raw.len().max(1) as f64;
            stroke_w.max(1.0 / 1024.0) * n
        } else if raw_windows[0].is_none() {
            stroke_w
        } else {
            0.0
        }
    } else if raw_windows[0].is_none() {
        stroke_w
    } else {
        0.0
    };
    let min_y = if value_side == 1 {
        if let Some(cats) = reg.axes.groups(1) {
            let n = cats.raw.len().max(1) as f64;
            stroke_w.max(1.0 / 1024.0) * n
        } else if raw_windows[1].is_none() {
            stroke_w
        } else {
            0.0
        }
    } else if raw_windows[1].is_none() {
        stroke_w
    } else {
        0.0
    };
    Ok((min_x, min_y))
}

pub(super) fn project_rug_segment(
    segments: &mut Vec<[Point2D; 2]>,
    projection: &crate::layout::Projection,
    side: AxisSide,
    baseline: RugBaseline,
    value: f64,
    length_fraction: f64,
) -> Result<(), Error> {
    let panel = projection.panel_box();
    let horizontal = value_axis_index(side) == 0;
    let (range, gaps, cross_gaps) = if horizontal {
        (
            projection.x_range(),
            projection.x_breaks(),
            projection.y_breaks(),
        )
    } else {
        (
            projection.y_range(),
            projection.y_breaks(),
            projection.x_breaks(),
        )
    };
    if !(range.0..=range.1).contains(&value) || gaps.iter().any(|gap| gap.contains_open(value)) {
        return Ok(());
    }
    // PixelRect uses upward-positive coordinates. Axis reversal changes where
    // a value falls, but a tick always extends inward from its chosen edge.
    let (edge, span) = match side {
        AxisSide::Bottom => (panel.y0, panel.height()),
        AxisSide::Top => (panel.y1, -panel.height()),
        AxisSide::Left => (panel.x0, panel.width()),
        AxisSide::Right => (panel.x1, -panel.width()),
    };
    let (along, start) = match baseline {
        RugBaseline::Edge => {
            let along = if horizontal {
                projection.try_project(value, projection.y_range().0)?.0
            } else {
                projection.try_project(projection.x_range().0, value)?.1
            };
            (along, edge)
        }
        RugBaseline::Coordinate(coord) => {
            if cross_gaps.iter().any(|gap| gap.contains_open(coord)) {
                return Ok(());
            }
            if horizontal {
                projection.try_project(value, coord)?
            } else {
                let (x, y) = projection.try_project(coord, value)?;
                (y, x)
            }
        }
    };
    ticks::append_screen_tick(
        segments,
        projection,
        value_axis_index(side),
        along,
        start,
        start + length_fraction * span,
    )
}

pub(crate) fn measure_marks(
    chart: &PlotDescription,
    context: &PlotMeasureContext<'_, '_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let reg = context.registered;
    let crate::orchestrator::registration::FamilyRef::Rugplot(prepared) = reg.family.as_ref()
    else {
        return Err(
            Error::Render("Rugplot measurement requires root-prepared marks".into()).into(),
        );
    };
    let length_fraction = chart.rug_length_spec().map_or_else(
        || theme.marks.get_extents().get_sampled_rug_height().as_f64(),
        crate::theme::RelativeSpacing::as_f64,
    );
    validate_fraction(length_fraction)?;
    let value_side = value_axis_index(prepared.side);
    ticks::TickLayout {
        marks: &prepared.ticks,
        role: ElementRole::Rug,
        ranges: prepared.ranges,
        expand: [value_side == 0, value_side == 1],
    }
    .measure(chart, context, theme, layout, |segments, _, value| {
        if length_fraction == 0. {
            return Ok(());
        }
        project_rug_segment(
            segments,
            &layout.projection,
            prepared.side,
            prepared.baseline,
            value,
            length_fraction,
        )
    })
}
