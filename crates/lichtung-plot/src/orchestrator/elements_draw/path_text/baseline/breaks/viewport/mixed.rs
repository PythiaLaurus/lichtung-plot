//! Certified clipping of a nonlinear CSS row on a continuous source cell.
//! Never infer the side of a panel edge from a sampling grid.

use super::super::super::projected::{self, Trace};
use super::{axes, push, CurveMap, Cut, Piece, Source};
use crate::numeric::{binary::units, interval::Interval as I};
use crate::{Error, Result};
use num_bigint::Sign;
use std::{ops::Range, rc::Rc};

type Limits = [Option<(f64, f64)>; 2];

pub(super) fn clip(
    piece: &Piece,
    map: CurveMap,
    limits: Limits,
    spans: Vec<Range<Cut>>,
) -> Result<Vec<Range<Cut>>> {
    piece.source.check_angle()?;
    let map = Rc::new(map);
    let mut kept = Vec::new();
    for span in spans {
        let part = Piece { span, ..*piece };
        part.cells(&map, |range, cell| {
            let mut scan = Scan {
                source: part.source,
                map: &map,
                limits,
                trace: Trace::new(part.source, &map, part.command, cell),
                pending: None,
                kept: &mut kept,
            };
            scan.visit(range)?;
            scan.flush()
        })?;
    }
    Ok(kept)
}

struct Scan<'a> {
    source: Source,
    map: &'a CurveMap,
    limits: Limits,
    trace: Trace,
    pending: Option<Crossing>,
    kept: &'a mut Vec<Range<Cut>>,
}

// Only this edge can change membership anywhere on the panel, and
// the derivative of its coordinate has a strict sign throughout.
struct Crossing {
    span: Range<Cut>,
    row: usize,
    lower: bool,
    edge: f64,
    derivative: I,
}

fn point(x: f64) -> I {
    I { low: x, high: x }
}

fn enclosure(cut: Cut) -> I {
    if cut.edge.is_none() || cut.t <= 0. || cut.t >= 1. {
        return point(cut.t);
    }
    I {
        low: (cut.t - cut.radius).next_down().max(0.),
        high: (cut.t + cut.radius).next_up().min(1.),
    }
}

fn problem(t: I, why: &str) -> Error {
    Error::Render(format!("mixed viewport at t={}..{}: {why}", t.low, t.high).into())
}

impl Scan<'_> {
    fn visit(&mut self, span: Range<Cut>) -> Result<()> {
        crate::operation::checkpoint()?;
        let (a, b) = (enclosure(span.start), enclosure(span.end));
        let t = I {
            low: a.low,
            high: b.high,
        };
        // The derivative belongs to the open cell. Anchor the mean
        // value bound strictly between the two incident root boxes.
        let m = a.high.midpoint(b.low);
        let interior = a.high < m && m < b.low;
        let (page, velocity) = if interior {
            self.trace.bounds(t, m)?
        } else {
            (self.trace.positions(t)?, None)
        };
        let mut crossing = None;
        let mut split = false;
        for (i, limit) in self.limits.into_iter().enumerate() {
            let Some((lo, hi)) = limit else {
                continue;
            };
            let p = page[i];
            if p.high < lo || p.low > hi {
                return self.flush();
            }
            for (edge, lower) in [(lo, true), (hi, false)] {
                if (lower && p.low >= edge) || (!lower && p.high <= edge) {
                    continue;
                }
                let Some(v) = velocity.map(|v| v[i]).filter(|v| v.low > 0. || v.high < 0.) else {
                    split = true;
                    continue;
                };
                // A monotone row can reach its extrema only at the ends.
                // This also resolves incident edges at a panel corner.
                let (worst, best) = if (v.low > 0.) == lower {
                    (span.start, span.end)
                } else {
                    (span.end, span.start)
                };
                if let Some(sign) = self.side(worst, i, edge)? {
                    if sign == Sign::NoSign || (sign == Sign::Plus) == lower {
                        continue;
                    }
                }
                if let Some(sign) = self.side(best, i, edge)? {
                    if sign == Sign::NoSign || (sign == Sign::Plus) != lower {
                        // At most the one incident point is retained.
                        return self.flush();
                    }
                }
                if crossing.is_some() {
                    split = true;
                }
                crossing = Some((i, lower, edge, v));
            }
        }
        if split {
            if !interior || span.end.t - span.start.t <= projected::MIN_WIDTH {
                return Err(problem(
                    t,
                    if !interior {
                        "cannot separate incident root boxes"
                    } else if velocity.is_none() {
                        "cannot bound an incident scale pole or derivative"
                    } else {
                        "cannot separate a panel contact or simultaneous crossings at binary64 precision"
                    },
                ));
            }
            self.visit(span.start..Cut::at(m))?;
            return self.visit(Cut::at(m)..span.end);
        }
        let Some((row, lower, edge, derivative)) = crossing else {
            self.flush()?;
            return self.keep(span);
        };
        // A bisection point can be exactly a root. Join neighboring
        // proofs of strict monotonicity before testing endpoint signs.
        if let Some(prev) = &mut self.pending {
            if prev.row == row
                && prev.lower == lower
                && (prev.derivative.low > 0.) == (derivative.low > 0.)
            {
                prev.span.end = span.end;
                prev.derivative.low = prev.derivative.low.min(derivative.low);
                prev.derivative.high = prev.derivative.high.max(derivative.high);
                return Ok(());
            }
        }
        self.flush()?;
        self.pending = Some(Crossing {
            span,
            row,
            lower,
            edge,
            derivative,
        });
        Ok(())
    }

    // Only an exactly representable source evaluation can settle an
    // ambiguous endpoint. In particular a rounded CSS zero is not proof.
    fn side(&self, cut: Cut, i: usize, edge: f64) -> Result<Option<Sign>> {
        let p = self.trace.positions(enclosure(cut))?[i];
        if p.low > edge {
            return Ok(Some(Sign::Plus));
        }
        if p.high < edge {
            return Ok(Some(Sign::Minus));
        }
        let (x, y) = self.map.before.apply(cut.point(self.source).into());
        let raw = [x, y];
        if !cut.verifies(self.source, &axes(self.map)?, raw)? {
            return Ok(None);
        }
        let coeffs = self.map.after.coeffs();
        let mut delta = (units(coeffs[i + 4])? - units(edge)?) << 1074_usize;
        for (j, value) in raw.into_iter().enumerate() {
            let scaled = self.map.scales[j].forward(value)?;
            delta += units(coeffs[i + 2 * j])? * (units(scaled)? - units(self.map.origins[j])?);
        }
        Ok(Some(delta.sign()))
    }

    fn flush(&mut self) -> Result<()> {
        let Some(c) = self.pending.take() else {
            return Ok(());
        };
        let inside = |cut: Cut| -> Result<bool> {
            let sign = self.side(cut, c.row, c.edge)?.ok_or_else(|| {
                problem(enclosure(cut), "cannot certify side at incident panel edge")
            })?;
            Ok(sign == Sign::NoSign || (sign == Sign::Plus) == c.lower)
        };
        let (a, b) = (c.span.start, c.span.end);
        match (inside(a)?, inside(b)?) {
            (true, true) => self.keep(c.span),
            (false, false) => Ok(()),
            (first, _) => {
                let root = self.isolate(&c)?;
                self.keep(if first { a..root } else { root..b })
            }
        }
    }

    // Existence and uniqueness are already proved. Interval Newton
    // encloses the root even if evaluating the midpoint loses its sign.
    fn isolate(&self, c: &Crossing) -> Result<Cut> {
        let start = enclosure(c.span.start);
        let end = enclosure(c.span.end);
        let mut t = I {
            low: start.high,
            high: end.low,
        };
        let mut v = c.derivative;
        loop {
            crate::operation::check()?;
            let m = t.low.midpoint(t.high);
            let f = self.trace.positions(point(m))?[c.row].add(point(-c.edge));
            let step = if v.low > 0. {
                f.neg().div_positive(v)
            } else {
                f.div_positive(v.neg())
            };
            let candidate = point(m).add(step);
            let mut next = I {
                low: t.low.max(candidate.low),
                high: t.high.min(candidate.high),
            };
            if f.high < 0. || f.low > 0. {
                if (f.high < 0.) == (v.low > 0.) {
                    next.low = next.low.max(m);
                } else {
                    next.high = next.high.min(m);
                }
            }
            if next.low > next.high {
                return Err(problem(t, "inconsistent root enclosure"));
            }
            if next.low <= t.low && next.high >= t.high {
                break;
            }
            t = next;
            if let Some(local) = self.trace.bounds(t, t.low.midpoint(t.high))?.1 {
                v.low = v.low.max(local[c.row].low);
                v.high = v.high.min(local[c.row].high);
            }
        }
        let mid = t.low.midpoint(t.high);
        let radius = (mid - t.low).max(t.high - mid).next_up();
        if mid - radius <= start.high || mid + radius >= end.low {
            return Err(problem(
                t,
                "cannot separate crossing from incident boundary",
            ));
        }
        let mut cut = Cut::at(mid);
        cut.radius = radius;
        cut.bracketed = true;
        Ok(cut)
    }

    fn keep(&mut self, span: Range<Cut>) -> Result<()> {
        if let Some(last) = self.kept.last_mut() {
            if last.end.t.total_cmp(&span.start.t).is_eq()
                && !last.end.singular
                && !span.start.singular
            {
                last.end = span.end;
                return Ok(());
            }
        }
        push(self.kept, span)
    }
}
