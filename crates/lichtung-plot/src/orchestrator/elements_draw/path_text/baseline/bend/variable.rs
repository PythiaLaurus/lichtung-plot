//! Reading frames and fold tests shared by native Béziers and projected
//! curves. All station lookup and derivative work ends at freeze time.

use super::super::{left, projected, Curve, Edge, ACCURACY};
use super::{bezier::Bezier, unsupported};
use crate::numeric::interval::Interval as I;
use crate::Result;
use kurbo::{CubicBez, ParamCurve, PathSeg, Point, Shape, Vec2};

// Adjacent quadrature panels on the same trace are one smooth curve.
// Keep their original cumulative lengths in source order even when the
// pen reads backwards. Only the selected panel needs a local inverse.
struct Panel<'a> {
    span: &'a projected::Span,
    distance: f64,
    length: f64,
}

impl<'a> Panel<'a> {
    fn at(edges: &'a [Edge], s: f64) -> Self {
        let origin = edges[0].start;
        let index = edges
            .partition_point(|e| e.end - origin < s)
            .min(edges.len() - 1);
        let edge = &edges[index];
        let Curve::Projected(span) = &edge.curve else {
            unreachable!("projected trace")
        };
        Self {
            span,
            distance: s - (edge.start - origin),
            length: edge.end - edge.start,
        }
    }

    fn frame(&self, offset: f64) -> Result<(f64, Vec2, f64)> {
        self.span.bend_frame(self.distance, self.length, offset)
    }
}

#[derive(Clone, Copy)]
pub(super) enum Guide<'a> {
    Bezier(CubicBez),
    Projected(&'a [Edge]),
}

#[derive(Clone, Copy)]
struct Frame {
    station: f64,
    position: Point,
    tangent: Vec2,
    curvature: f64,
}

pub(super) struct Variable<'a> {
    guide: Guide<'a>,
    length: f64,
    offset: f64,
    sign: f64,
    pivot: Vec2,
    // Neighbouring Hermite pieces share an endpoint, and vertical
    // edges share a normal. Only keep the most recent exact station.
    last: std::cell::Cell<Option<Frame>>,
}

impl<'a> Variable<'a> {
    pub(super) fn new(guide: Guide<'a>, length: f64, offset: f64, sign: f64, pivot: Vec2) -> Self {
        Self {
            guide,
            length,
            offset,
            sign,
            pivot,
            last: std::cell::Cell::new(None),
        }
    }

    fn bezier(&self, cubic: CubicBez) -> Bezier {
        Bezier {
            cubic,
            length: self.length,
            offset: self.offset,
        }
    }

    fn distance(&self, x: f64) -> f64 {
        if self.sign > 0. {
            x
        } else {
            self.length - x
        }
    }

    fn frame(&self, s: f64) -> Result<Frame> {
        if let Some(frame) = self
            .last
            .get()
            .filter(|f| f.station.to_bits() == s.to_bits())
        {
            return Ok(frame);
        }
        let (p, v, k) = match self.guide {
            Guide::Bezier(cubic) => self.bezier(cubic).frame(s)?,
            Guide::Projected(edges) => {
                let panel = Panel::at(edges, s);
                let (t, v, k) = panel.frame(self.offset)?;
                (panel.span.point(t)?, v, k)
            }
        };
        let frame = Frame {
            station: s,
            position: p - self.pivot,
            tangent: v,
            curvature: k,
        };
        self.last.set(Some(frame));
        Ok(frame)
    }

    pub(super) fn point(&self, x: f64, y: f64) -> Result<(Point, Vec2, f64)> {
        let frame = self.frame(self.distance(x))?;
        let p = frame.position + left(frame.tangent) * (self.offset - self.sign * y);
        Ok((p, frame.tangent * self.sign, frame.curvature * self.sign))
    }

    pub(super) fn bounds(&self, start: f64, seg: PathSeg, ink: bool) -> Result<Option<[f64; 4]>> {
        let rect = seg.bounding_box();
        let a = self.distance(rect.x0 - start);
        let b = self.distance(rect.x1 - start);
        let lo = a.min(b) - ACCURACY;
        let hi = a.max(b) + ACCURACY;
        let y = I {
            low: rect.y0,
            high: rect.y1,
        };
        let regular = |k: I| {
            let k = if self.sign < 0. { k.neg() } else { k };
            !ink || k.mul(y).high < 1.
        };
        let bounds = match self.guide {
            Guide::Bezier(cubic) => self.bezier(cubic).bounds(lo, hi)?,
            Guide::Projected(edges) => {
                let first = Panel::at(edges, lo);
                let last = Panel::at(edges, hi);
                // The panels already enclose the entire pen x range.
                // Tighten near a possible fold or an unresolved domain.
                let t = I {
                    low: first.span.domain().start,
                    high: last.span.domain().end,
                };
                let coarse = first.span.curvature_bounds(t, self.offset);
                if coarse.is_some_and(|k| regular(k[0])) {
                    coarse
                } else {
                    let t = I {
                        low: first.frame(self.offset)?.0,
                        high: last.frame(self.offset)?.0,
                    };
                    first.span.curvature_bounds(t, self.offset)
                }
            }
        };
        let Some(k) = bounds else { return Ok(None) };
        if !regular(k[0]) {
            // An enclosure can straddle the limit even though the
            // contour does not. Only reject a witnessed fold here.
            for p in [seg.start(), seg.end()] {
                let (_, _, curvature) = self.point(p.x - start, p.y)?;
                if curvature * p.y >= 1. {
                    return Err(unsupported(&format!(
                        "curvature folds the normal map at pen ({}, {})",
                        p.x, p.y
                    )));
                }
            }
            return Ok(None);
        }
        Ok(Some(k.map(|i| i.low.abs().max(i.high.abs()))))
    }
}
