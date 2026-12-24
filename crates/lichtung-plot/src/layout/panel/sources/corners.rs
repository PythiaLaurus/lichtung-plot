//! Geometric eligibility for automatic and target numeric locators.

use super::super::projection::{axis_quanta, ratio_position, AxisMapping};
use super::{AxisSide, Projection};
use crate::layout::kernel::SpatialRounding;
use crate::theme::{spacing::ExactLength, FrameTheme, TickTheme};
use crate::{Error, Result};

/// An axis-parallel interval in the same CSS quanta as the painted ticks.
/// The display domain and the mark projection remain unchanged.
#[derive(Clone, Copy)]
pub(super) struct CornerSpan<'a> {
    range: (f64, f64),
    scaled_input: bool,
    mapping: AxisMapping<'a>,
    origin: i64,
    span: i64,
    lower: i64,
    upper: i64,
}

impl<'a> CornerSpan<'a> {
    pub(super) fn new(
        projection: &'a Projection,
        side: AxisSide,
        range: (f64, f64),
        scaled_input: bool,
        frame: Option<&FrameTheme>,
        ticks: Option<&TickTheme>,
    ) -> Result<Option<Self>> {
        let (Some(frame), Some(ticks)) = (frame, ticks) else {
            return Ok(None);
        };
        // An invisible stroke has no corner ink. Adjacent binary64 endpoints
        // have no representable interior; retain their existing endpoint source.
        if frame.get_stroke().get_color().get_alpha() == 0.0
            || ticks.get_stroke().get_color().get_alpha() == 0.0
            || range.0.next_up() >= range.1
        {
            return Ok(None);
        }

        let panel = projection.panel_box();
        let sides = frame.get_sides();
        let (start, end, lower, upper) = match side {
            AxisSide::Bottom => (panel.x0, panel.x1, sides.get_left(), sides.get_right()),
            AxisSide::Left => (panel.y0, panel.y1, sides.get_bottom(), sides.get_top()),
        };
        if !lower && !upper {
            return Ok(None);
        }

        // Leave one tick length of clear space between the two stroke edges.
        // Round the complete requirement outward to the native spatial lattice.
        let clearance = ExactLength::pixels(f64::from(ticks.get_length()))?
            .add_pixels(f64::from(frame.get_stroke().get_width()) / 2.0)?
            .add_pixels(f64::from(ticks.get_stroke().get_width()) / 2.0)?
            .round(SpatialRounding::Ceil)?
            .quanta();
        let (origin, span) = axis_quanta(start, end)?;
        Ok(Some(Self {
            range,
            scaled_input,
            mapping: projection.axis_mapping(side),
            origin,
            span,
            lower: if lower { clearance } else { 0 },
            upper: span - if upper { clearance } else { 0 },
        }))
    }

    fn contains(self, value: f64) -> Result<bool> {
        let key = if self.scaled_input {
            for gap in self.mapping.breaks {
                if gap.upper() > 0.0
                    && (gap.lower() <= 0.0 || value > crate::numeric::log10(gap.lower())?)
                    && value < crate::numeric::log10(gap.upper())?
                {
                    return Ok(false);
                }
            }
            let Some(key) = self.mapping.scaled_key(value) else {
                return Ok(false);
            };
            key
        } else {
            if self.mapping.in_break(value) {
                return Ok(false);
            }
            let Some(key) = self.mapping.key(value)? else {
                return Ok(false);
            };
            key
        };
        let center = ratio_position(
            self.origin,
            self.span,
            u128::from(key),
            u128::from(u64::MAX),
        )
        .ok_or_else(|| Error::Render("automatic tick position overflow".into()))?;
        let offset = center - self.origin;
        Ok(self.lower <= offset && offset <= self.upper)
    }

    /// Keep the complete eligible portion of an automatic source, before
    /// producing numeric operands, labels, and their measured layout.
    pub(super) fn select(self, mut positions: Vec<f64>) -> Result<Option<Vec<f64>>> {
        crate::operation::check()?;
        let mut retained = 0;
        for index in 0..positions.len() {
            let position = positions[index];
            if self.contains(position)? {
                positions[retained] = position;
                retained += 1;
            }
        }
        positions.truncate(retained);
        Ok((!positions.is_empty()).then_some(positions))
    }

    pub(super) fn midpoint(self) -> Result<Option<f64>> {
        let original = f64::midpoint(self.range.0, self.range.1);
        if self.contains(original)? {
            return Ok(Some(original));
        }
        if self.lower > self.upper || self.span == 0 {
            return Ok(None);
        }
        // An asymmetric frame can leave its eligible interval away from the
        // domain midpoint. Use its actual center, then verify the projection
        // after exact binary64 conversion rather than inventing a position.
        let offset = self.lower + (self.upper - self.lower) / 2;
        let offset = if self.mapping.reversed {
            self.span - offset
        } else {
            offset
        };
        let offset_usize = usize::try_from(offset)
            .map_err(|_| Error::Render("automatic tick offset overflow".into()))?;
        let span_usize = usize::try_from(self.span)
            .map_err(|_| Error::Render("automatic tick span overflow".into()))?;
        let value = if self.scaled_input {
            self.mapping.scaled_at_offset(offset_usize, span_usize)?
        } else {
            self.mapping.at_offset(offset_usize, span_usize)?
        };
        if let Some(value) = value {
            for candidate in [value, value.next_down(), value.next_up()] {
                if candidate >= self.range.0
                    && candidate <= self.range.1
                    && self.contains(candidate)?
                {
                    return Ok(Some(candidate));
                }
            }
        }
        // A visual gap has no inverse; its raw boundaries are still legal.
        for interval in self.mapping.breaks {
            for edge in [interval.lower(), interval.upper()] {
                let candidate = if self.scaled_input {
                    if edge <= 0.0 {
                        continue;
                    }
                    crate::numeric::log10(edge)?
                } else {
                    edge
                };
                if candidate >= self.range.0
                    && candidate <= self.range.1
                    && self.contains(candidate)?
                {
                    return Ok(Some(candidate));
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        style::LinePattern,
        theme::{FrameSides, StrokeTheme},
        Color,
    };

    fn stroke(width: f32) -> StrokeTheme {
        StrokeTheme::new(Color::rgb(0, 0, 0), width, LinePattern::Solid).unwrap()
    }

    #[test]
    fn clearance_uses_projected_quantum_positions_and_the_real_frame_sides() {
        let frame = FrameTheme::new(
            FrameSides::new(true, true, true, true).unwrap(),
            stroke(0.8),
        )
        .unwrap();
        let ticks = TickTheme::new(stroke(0.8), 5).unwrap();
        let projection = Projection::new((2.0, 13.0), (2.0, 13.0), (0.1, 440.1, -0.1, 439.9));
        for side in [AxisSide::Bottom, AxisSide::Left] {
            let range = match side {
                AxisSide::Bottom => projection.x_range(),
                AxisSide::Left => projection.y_range(),
            };
            let span = CornerSpan::new(&projection, side, range, false, Some(&frame), Some(&ticks))
                .unwrap()
                .unwrap();
            assert_eq!(span.lower, 5940);
            assert_eq!(span.span - span.upper, 5940);
            assert_eq!(
                span.select(vec![2.0, 2.1, 2.2, 4.0, 12.8, 12.9, 13.0])
                    .unwrap()
                    .unwrap(),
                [2.2, 4.0, 12.8]
            );
        }

        let left = FrameTheme::new(
            FrameSides::new(false, false, false, true).unwrap(),
            stroke(0.8),
        )
        .unwrap();
        let span = CornerSpan::new(
            &projection,
            AxisSide::Bottom,
            projection.x_range(),
            false,
            Some(&left),
            Some(&ticks),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            span.select(vec![2.0, 4.0, 13.0]).unwrap().unwrap(),
            [4.0, 13.0]
        );
        assert!(CornerSpan::new(
            &projection,
            AxisSide::Left,
            projection.y_range(),
            false,
            Some(&left),
            Some(&ticks)
        )
        .unwrap()
        .is_none());
        assert!(CornerSpan::new(
            &projection,
            AxisSide::Bottom,
            projection.x_range(),
            false,
            None,
            Some(&ticks)
        )
        .unwrap()
        .is_none());
        assert!(CornerSpan::new(
            &projection,
            AxisSide::Bottom,
            projection.x_range(),
            false,
            Some(&frame),
            None
        )
        .unwrap()
        .is_none());
    }

    #[test]
    fn singleton_uses_the_eligible_span_and_adjacent_domains_keep_real_positions() {
        let frame = FrameTheme::new(
            FrameSides::new(false, false, false, true).unwrap(),
            stroke(2.0),
        )
        .unwrap();
        let ticks = TickTheme::new(stroke(4.0), 9).unwrap();
        let projection = Projection::new((0.0, 20.0), (0.0, 1.0), (0.0, 20.0, 0.0, 20.0));
        let span = CornerSpan::new(
            &projection,
            AxisSide::Bottom,
            projection.x_range(),
            false,
            Some(&frame),
            Some(&ticks),
        )
        .unwrap()
        .unwrap();
        // The original midpoint (10) is too close to the visible left side.
        assert_eq!(span.midpoint().unwrap(), Some(16.0));
        assert_eq!(
            span.select(vec![11.0, 12.0, 20.0]).unwrap().unwrap(),
            [12.0, 20.0]
        );

        let reversed = projection
            .with_axis_transforms(
                crate::coordinates::AxisScale::Linear,
                crate::coordinates::AxisScale::Linear,
                true,
                false,
                Vec::new(),
                Vec::new(),
                crate::coordinates::Aspect::Auto,
            )
            .unwrap();
        let span = CornerSpan::new(
            &reversed,
            AxisSide::Bottom,
            reversed.x_range(),
            false,
            Some(&frame),
            Some(&ticks),
        )
        .unwrap()
        .unwrap();
        assert_eq!(span.midpoint().unwrap(), Some(4.0));
        assert_eq!(
            span.select(vec![0.0, 8.0, 9.0]).unwrap().unwrap(),
            [0.0, 8.0]
        );

        let adjacent =
            Projection::new((1.0, 1.0_f64.next_up()), (0.0, 1.0), (0.0, 20.0, 0.0, 20.0));
        assert!(CornerSpan::new(
            &adjacent,
            AxisSide::Bottom,
            adjacent.x_range(),
            false,
            Some(&frame),
            Some(&ticks)
        )
        .unwrap()
        .is_none());

        // Scaled exponent-space inputs on Log10 axes project through scaled_key
        // and return exponent-space midpoints without inverting back to raw data.
        let log_proj = Projection::new((1.0, 10_000.0), (0.0, 1.0), (0.0, 400.0, 0.0, 200.0))
            .with_axis_transforms(
                crate::coordinates::AxisScale::Log10,
                crate::coordinates::AxisScale::Linear,
                false,
                false,
                Vec::new(),
                Vec::new(),
                crate::coordinates::Aspect::Auto,
            )
            .unwrap();
        let all_sides = FrameTheme::new(
            FrameSides::new(true, true, true, true).unwrap(),
            stroke(0.8),
        )
        .unwrap();
        let log_ticks = TickTheme::new(stroke(0.8), 5).unwrap();
        let scaled_range = log_proj.axis_mapping(AxisSide::Bottom).scaled_range;
        let log_span = CornerSpan::new(
            &log_proj,
            AxisSide::Bottom,
            scaled_range,
            true,
            Some(&all_sides),
            Some(&log_ticks),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            log_span
                .select(vec![0.0, 1.0, 2.0, 3.0, 4.0])
                .unwrap()
                .unwrap(),
            [1.0, 2.0, 3.0]
        );
        assert_eq!(log_span.midpoint().unwrap(), Some(2.0));
    }
}
