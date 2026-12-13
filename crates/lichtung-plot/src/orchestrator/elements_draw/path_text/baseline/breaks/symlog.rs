//! SymLog thresholds change the derivative, not the selected run. Intersect
//! the original command (not a rounded subcurve at a break) and carry the
//! analytic branch into both endpoint derivatives of each smooth interval.

use super::{axes, crossings, AxisScale, Branch, Cell, CurveMap, Cut, Piece, Source};
use crate::Result;
use num_bigint::Sign;
use std::rc::Rc;

impl Branch {
    fn cross(self, level: f64) -> Result<Self> {
        let outside = if level < 0. {
            Self::Negative
        } else {
            Self::Positive
        };
        if self == Self::Central {
            Ok(outside)
        } else if self == outside {
            Ok(Self::Central)
        } else {
            Err(crossings::unresolved())
        }
    }
}

impl Piece {
    pub(super) fn smooth(
        &self,
        map: &Rc<CurveMap>,
        mut visit: impl FnMut(Source, Cell) -> Result<()>,
    ) -> Result<()> {
        crate::operation::checkpoint()?;
        // Preserve the exact straight-image path even if the two
        // thresholds would round to the same ordering parameter.
        if let Source::Line(..) = self.source {
            let a = self.span.start.point(self.source);
            let b = self.span.end.point(self.source);
            if super::projected::axial(a, b, map.before)? {
                return self.restrict(map, |line| visit(line, Cell::WHOLE));
            }
        }
        self.cells(map, |span, cell| {
            let piece = Self { span, ..*self };
            piece.restrict(map, |s| visit(s, cell)).map_err(|e| {
                e.with_prefix(&format!(
                    "SymLog source t={}..{}",
                    piece.span.start.t, piece.span.end.t
                ))
            })
        })
    }

    // The viewport solver needs the same one-sided branches, but on
    // original command parameters, before rounding any subcurve.
    pub(super) fn cells(
        &self,
        map: &CurveMap,
        mut visit: impl FnMut(std::ops::Range<Cut>, Cell) -> Result<()>,
    ) -> Result<()> {
        let axes = axes(map)?;
        let mut branches = [Branch::Central; 2];
        let mut events = Vec::new();
        for (i, scale) in map.scales.iter().enumerate() {
            let AxisScale::SymLog { linthresh: h, .. } = *scale else {
                continue;
            };
            // Signs immediately after t=0 are exact also for endpoint
            // contacts and for curves lying on a threshold throughout.
            let below = axes[i].crossings(i, self.source, -h, &mut events)?;
            let above = axes[i].crossings(i, self.source, h, &mut events)?;
            if below == Sign::Minus {
                branches[i] = Branch::Negative;
            }
            if above == Sign::Plus {
                branches[i] = Branch::Positive;
            }
        }
        events.sort_unstable_by(|a, b| a.t.total_cmp(&b.t));
        let mut cell = |start: Cut, end: Cut, branches| {
            let share = (end.t - start.t) / (self.span.end.t - self.span.start.t);
            visit(
                start..end,
                Cell {
                    branches,
                    share,
                    span: Some([start.t, end.t]),
                },
            )
        };
        let mut start = self.span.start;
        let end = self.span.end;
        let mut previous: Option<Cut> = None;
        for event in events {
            crate::operation::check()?;
            let (axis, level) = event.edge.expect("threshold crossing");
            if !event.compare(end, self.source, &axes)?.is_lt() {
                break;
            }
            if let Some(prev) = previous {
                if prev.edge == event.edge && prev.compare(event, self.source, &axes)?.is_eq() {
                    return Err(crossings::unresolved());
                }
            }
            if start.compare(event, self.source, &axes)?.is_lt() {
                cell(start, event, branches)?;
                start = event;
            }
            // A crossing at the break's start selects the outgoing side;
            // at its end we already stopped with the incoming side.
            branches[axis] = branches[axis].cross(level)?;
            previous = Some(event);
        }
        cell(start, end, branches)
    }
}
