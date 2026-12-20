//! A scale bar measures one local interval. Invert the chosen page anchor
//! before adding the physical difference; never derive a whole-axis ratio.
use super::{whole, GuideSnapshot, Point2D, Projection};
use crate::{
    coordinates::DataAreaCorner,
    elements::{GuideGeometry, GuideSpec},
    layout::{AxisSide, PixelRect},
    units::Unit,
    Error, Result,
};

const INSET: f64 = 12.;

fn invalid(message: &str) -> Error {
    Error::Data(format!("scale_bar: {message}").into())
}

/// Required panel-edge margins for the segment and its complete label:
/// left, right, bottom, top. The 12px corner inset remains the base margin;
/// a visible frame stroke and line ink may require more room so the complete
/// footprint keeps a reading gap from the frame's inner edge.
pub(crate) fn margins(frame: Option<&crate::theme::FrameTheme>, line_width: f64) -> [f64; 4] {
    let mut margins = [INSET; 4];
    let line_half = if line_width.is_finite() && line_width > 0.0 {
        line_width / 2.0
    } else {
        0.0
    };
    if let Some(frame) = frame {
        let stroke = frame.get_stroke();
        if stroke.get_width() > 0.0 && stroke.get_color().get_alpha() > 0.0 {
            let needed =
                f64::from(stroke.get_width()) / 2.0 + crate::layout::LABEL_CLEARANCE + line_half;
            let sides = frame.get_sides();
            if sides.get_left() {
                margins[0] = margins[0].max(needed);
            }
            if sides.get_right() {
                margins[1] = margins[1].max(needed);
            }
            if sides.get_bottom() {
                margins[2] = margins[2].max(needed);
            }
            if sides.get_top() {
                margins[3] = margins[3].max(needed);
            }
        }
    }
    margins
}

pub(crate) fn interior(panel: PixelRect, [left, right, bottom, top]: [f64; 4]) -> PixelRect {
    PixelRect::new(
        panel.x0 + left,
        panel.x1 - right,
        panel.y0 + bottom,
        panel.y1 - top,
    )
}

fn check_vertical_anchor(projection: &Projection, top: bool, margin: f64) -> Result<()> {
    if let Some(map) = projection.axis_mapping(AxisSide::Left).map {
        let relative = margin / projection.panel_box().height();
        let fraction = if top == projection.y_reversed() {
            relative
        } else {
            1. - relative
        };
        if map.unproject_fraction(fraction).is_none() {
            return Err(invalid("anchor lies inside a y axis break"));
        }
    }
    Ok(())
}

pub(super) fn measure(
    guide: &GuideSpec,
    projection: &Projection,
    forest_log: bool,
    effective: Option<&Unit>,
    margins: [f64; 4],
) -> Result<GuideSnapshot> {
    let GuideGeometry::ScaleBar { anchor, .. } = *guide.geometry() else {
        unreachable!()
    };
    let axis = effective
        .ok_or_else(|| invalid("a measured numeric x axis is required; declare x_unit"))?;
    let delta = guide.scale_bar_delta(axis)?;
    let right = matches!(
        anchor,
        DataAreaCorner::BottomRight | DataAreaCorner::TopRight
    );
    let top = matches!(anchor, DataAreaCorner::TopLeft | DataAreaCorner::TopRight);
    let panel = projection.panel_box();
    let [left_margin, right_margin, bottom_margin, top_margin] = margins;
    let area = interior(panel, margins);
    if area.width() <= 0. || area.height() <= 0. {
        return Err(invalid("panel has no space for a scale bar"));
    }
    if projection.has_custom_coordinates()
        || projection.has_slot_remap(0)
        || projection.x_scale().is_function()
    {
        return Err(invalid(
            "cannot certify a local horizontal distance on this projection",
        ));
    }
    let edge = AxisSide::Bottom;
    let mapping = projection.axis_mapping(edge);
    let descending = right != projection.x_reversed();
    let horizontal_margin = if right { right_margin } else { left_margin };
    let inset = horizontal_margin / panel.width();
    let fraction = if descending { 1. - inset } else { inset };
    let (lo, hi) = mapping.scaled_range;
    let scaled = match mapping.map {
        Some(map) => map
            .unproject_fraction(fraction)
            .ok_or_else(|| invalid("anchor lies inside an x axis break"))?,
        None => lo * (1. - fraction) + hi * fraction,
    };
    let start = mapping.scale.inverse(scaled)?;
    // Forest stores log10 coordinates on its otherwise linear projection.
    let raw = if forest_log {
        10_f64.powf(start)
    } else {
        start
    };
    let end = if descending { raw - delta } else { raw + delta };
    let end = if forest_log {
        crate::numeric::log10(end)?
    } else {
        end
    };
    let (low, high) = projection.x_range();
    if !end.is_finite() || start.min(end) < low || start.max(end) > high {
        return Err(invalid(
            "requested x difference does not fit the visible domain at this anchor",
        ));
    }
    if projection
        .x_breaks()
        .iter()
        .any(|gap| start.min(end) < gap.upper() && start.max(end) > gap.lower())
    {
        return Err(invalid("requested x difference crosses an axis break"));
    }
    let x0 = projection.try_project_axis(edge, start)?;
    let x1 = projection.try_project_axis(edge, end)?;
    let expected = if right { area.x1 } else { area.x0 };
    if (x0 - expected).abs() > 1. / 1024.
        || (if right { x0 - x1 } else { x1 - x0 }) <= 0.
        || x1 < area.x0
        || x1 > area.x1
    {
        return Err(invalid(
            "endpoints collapse or exceed the available panel space",
        ));
    }
    let vertical_margin = if top { top_margin } else { bottom_margin };
    let y = if top { area.y1 } else { area.y0 };
    check_vertical_anchor(projection, top, vertical_margin)?;
    let points = vec![Point2D::new(x0, y), Point2D::new(x1, y)];
    Ok(GuideSnapshot {
        pieces: vec![whole(points)],
        scale_label: Some((
            Point2D::new((x0 + x1) * 0.5, y + if top { -5. } else { 5. }),
            top,
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        coordinates::{Aspect, AxisInterval, AxisScale},
        elements::ScaleBarOptions,
    };

    fn span(projection: &Projection, length: f64, anchor: DataAreaCorner) -> Result<f64> {
        let bar =
            GuideSpec::scale_bar(length, ScaleBarOptions::default().unit("m")?.anchor(anchor))?;
        let snapshot = measure(
            &bar,
            projection,
            false,
            Some(&Unit::parse("km")?),
            [INSET; 4],
        )?;
        let points = &snapshot.pieces[0].points;
        Ok(points[1].x - points[0].x)
    }

    #[test]
    fn scale_bar_margins_cover_the_frame_inner_edge_and_line_ink() -> Result<()> {
        use crate::style::LinePattern;
        use crate::theme::{Color, FrameSides, FrameTheme, StrokeTheme};

        let frame = FrameTheme::new(
            FrameSides::new(true, false, true, true)?,
            StrokeTheme::new(Color::rgb(0, 0, 0), 30.0, LinePattern::Solid)?,
        )?;
        let result = margins(Some(&frame), 4.0);
        assert_eq!(
            result.map(f64::to_bits),
            [19.0_f64, 12.0, 19.0, 19.0].map(f64::to_bits)
        );

        let projection = Projection::new((0., 10.), (0., 1.), (0., 400., 0., 100.));
        let bar = GuideSpec::scale_bar(
            500.0,
            ScaleBarOptions::default()
                .unit("m")?
                .anchor(DataAreaCorner::TopRight),
        )?;
        let snapshot = measure(&bar, &projection, false, Some(&Unit::parse("km")?), result)?;
        let points = &snapshot.pieces[0].points;
        assert_eq!(points[0].x.to_bits(), 388.0_f64.to_bits());
        assert_eq!(points[1].x.to_bits(), 368.0_f64.to_bits());
        assert_eq!(points[0].y.to_bits(), 81.0_f64.to_bits());
        Ok(())
    }

    #[test]
    fn scale_bar_inverts_local_log_anchor_and_respects_reversal() -> Result<()> {
        let base = Projection::new((1., 100.), (0., 1.), (10., 410., 0., 100.));
        for reversed in [false, true] {
            let projection = base.clone().with_axis_transforms(
                AxisScale::Log10,
                AxisScale::Linear,
                reversed,
                false,
                vec![],
                vec![],
                Aspect::Auto,
            )?;
            let start = 10_f64.powf(if reversed { 1.94 } else { 0.06 });
            let end = if reversed { start - 0.5 } else { start + 0.5 };
            let expected = 200. * (end / start).log10().abs();
            let actual = span(&projection, 500., DataAreaCorner::BottomLeft)?;
            assert!((actual - expected).abs() <= 1. / 1024.);
        }
        Ok(())
    }

    #[test]
    fn scale_bar_measures_symlog_at_both_corners() -> Result<()> {
        let scale = AxisScale::symlog(1., 1., 10.)?;
        let base = Projection::new((-10., 1000.), (0., 1.), (0., 500., 0., 120.));
        let projection = base.with_axis_transforms(
            scale.clone(),
            AxisScale::Linear,
            false,
            false,
            vec![],
            vec![],
            Aspect::Auto,
        )?;
        let lo = scale.forward(-10.)?;
        let hi = scale.forward(1000.)?;
        for (anchor, fraction, delta) in [
            (DataAreaCorner::TopLeft, 12. / 500., 2.),
            (DataAreaCorner::TopRight, 1. - 12. / 500., -2.),
        ] {
            let start = scale.inverse(lo + fraction * (hi - lo))?;
            let expected =
                500. * (scale.forward(start + delta)? - scale.forward(start)?) / (hi - lo);
            assert!((span(&projection, 2000., anchor)? - expected).abs() <= 1. / 1024.);
        }
        Ok(())
    }

    #[test]
    fn scale_bar_rejects_the_corner_in_a_vertical_gap_after_reversal() -> Result<()> {
        for reversed in [false, true] {
            let projection = Projection::new((0., 10.), (0., 1.), (0., 400., 0., 100.))
                .with_axis_transforms(
                    AxisScale::Linear,
                    AxisScale::Linear,
                    false,
                    reversed,
                    vec![],
                    vec![AxisInterval::open(0.08, 0.32)?],
                    Aspect::Auto,
                )?;
            let mut corners = [DataAreaCorner::BottomLeft, DataAreaCorner::TopLeft];
            if reversed {
                corners.reverse();
            }
            assert!(span(&projection, 500., corners[0])
                .unwrap_err()
                .to_string()
                .contains("y axis break"));
            assert!(span(&projection, 500., corners[1])? > 0.);
        }
        Ok(())
    }

    #[test]
    fn scale_bar_rejects_crossing_a_break_or_running_out_of_space() -> Result<()> {
        let base = Projection::new((0., 10.), (0., 1.), (0., 400., 0., 100.));
        let corner = DataAreaCorner::TopRight;
        assert!((span(&base, 500., corner)? + 20.).abs() < 1e-9);
        assert!(span(&base, 9500., corner).is_err());
        assert!(span(&base, 1e-12, corner).is_err());
        let projection = base.with_axis_transforms(
            AxisScale::Linear,
            AxisScale::Linear,
            false,
            false,
            vec![AxisInterval::open(4., 6.)?],
            vec![],
            Aspect::Auto,
        )?;
        assert!(span(&projection, 500., corner)? < -20.);
        assert!(span(&projection, 7000., corner).is_err());
        Ok(())
    }
}
