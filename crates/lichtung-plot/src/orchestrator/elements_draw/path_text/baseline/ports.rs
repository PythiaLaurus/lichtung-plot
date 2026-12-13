//! A terminal normal cuts just the visit incident on that end. Follow Q
//! only while its projection on the endpoint tangent increases. Once the
//! route turns back, even a coincident later pass owns a different frame.

use super::{Curve, Mileage, Part, Station};
use crate::layout::text::{
    path::{PathPlan, TravelClip, UnitClip},
    TextLinePlan,
};
use crate::{Error, Result};
use kurbo::{BezPath, ParamCurve, ParamCurveDeriv, Point, Rect, Shape, Vec2};

impl Station<'_> {
    /// Does the occupied interval touch only collinear lines in the
    /// same direction? A full closed turn cannot be straight.
    pub(in super::super) fn straight_span(&self, reverse: bool) -> Result<bool> {
        let (lo, hi) = self.source_interval(self.interval, reverse);
        if lo >= hi || (self.closed && hi.difference(lo) >= self.length) {
            return Ok(false);
        }
        let mut expected = None;
        for (a, b) in self.part.travel_ranges(lo, hi) {
            for edge in self.part.interval_edges(a, b) {
                crate::operation::check()?;
                if !check_straight_edge(edge, &mut expected) {
                    return Ok(false);
                }
            }
        }
        Ok(expected.is_some())
    }

    pub(in super::super) fn clip_units(
        &self,
        path: &mut PathPlan,
        line: &TextLinePlan,
        reverse: bool,
        pivot: Vec2,
    ) -> Result<()> {
        let Some(ports) = self.ports else {
            return Ok(());
        };
        if self.straight_clip {
            path.clip = Some(TravelClip::new(
                ports.frames.map(|p| p.0),
                self.tangent,
                pivot,
                line,
            )?);
            return Ok(());
        }

        // Work with the actual displaced geometry, not just pen intervals.
        // In particular an entirely off-guide unit may extend back inside,
        // and transparent paint still owns a clipped outline.
        let units = &path.metrics.units;
        let mut boxes =
            crate::data::source::collect_source(units.iter().map(|_| Ok(None::<Rect>)))?;
        line.visit_geometry_bounds(Some(path), |i, ink| {
            crate::operation::check()?;
            let rect = units[i].transform().transform_rect_bbox(ink.rect());
            boxes[i] = Some(boxes[i].map_or(rect, |prior| prior.union(rect)));
            Ok(())
        })?;
        let mut masks =
            crate::data::source::collect_source(units.iter().map(|_| Ok(None::<UnitClip>)))?;
        let (first, last) = ports.limits;
        let source = |s: Mileage| if reverse { s.reflected(self.length) } else { s };
        for (end, (point, tangent)) in ports.frames.into_iter().enumerate() {
            let point = point - pivot;
            let tail = end == 1;
            let inward = if tail { -tangent } else { tangent };
            let axis = if reverse { -tangent } else { tangent };
            let mut prior = source(if tail { last } else { first });
            for step in 0..units.len() {
                crate::operation::check()?;
                let i = if tail ^ self.flipped {
                    units.len() - 1 - step
                } else {
                    step
                };
                let Some(bounds) = boxes[i] else { continue };
                // Ask for a direction certificate only if this plane could
                // actually cut ink. Keep the intervening travel in the test.
                let nearest = Point::new(
                    if inward.x >= 0. { bounds.x0 } else { bounds.x1 },
                    if inward.y >= 0. { bounds.y0 } else { bounds.y1 },
                );
                if (nearest - point).dot(inward) >= 0. {
                    continue;
                }
                let (a, b) = units[i].pen;
                let (lo, hi) = self.pen_stations(a, b);
                let s = source(self.unit_station(a, b).clamp(first, last));
                let (from, to) = if prior < s { (prior, s) } else { (s, prior) };
                if !self.part.forward(from, to, axis)? {
                    // A single rigid unit spanning a turn and the port
                    // cannot be assigned two different visits.
                    if (tail && hi > last) || (!tail && lo < first) {
                        return Err(Error::Render(format!(
                            "pathtext unit {}..{} turns back before clip port {end}; cannot establish a local cut", lo.0, hi.0
                        ).into()));
                    }
                    break;
                }
                prior = s;
                trim(&mut masks[i], bounds, point, inward)?;
            }
        }
        path.unit_clips = masks;
        Ok(())
    }
}

impl Part {
    pub(super) fn source_position(&self, station: Mileage, reverse: bool) -> Mileage {
        let s = if self.closed {
            station.wrapped(self.length)
        } else {
            station
        };
        if reverse {
            s.reflected(self.length)
        } else {
            s
        }
    }

    /// Resolve the directed one-sided limit only at an actual knot.
    /// Otherwise the two sides select the same edge, even if the rounded
    /// coordinate alone equals an endpoint.
    pub(super) fn source_frame(
        &self,
        mut s: Mileage,
        reverse: bool,
        forward: bool,
    ) -> Result<(Point, Vec2)> {
        if self.closed {
            if forward && s == self.length.into() {
                s = 0.0.into();
            } else if !forward && s == 0.0.into() {
                s = self.length.into();
            }
        }
        let index = self
            .edges
            .partition_point(|edge| {
                let end = Mileage::from(edge.end);
                s > end || (forward && s == end)
            })
            .min(self.edges.len() - 1);
        let edge = &self.edges[index];
        let t = edge.parameter(s, self.offset)?;
        let (point, tangent) = edge.curve.sample(t)?;
        self.frame(point, tangent, reverse)
    }

    pub(super) fn side_frame(
        &self,
        station: Mileage,
        reverse: bool,
        departing: bool,
    ) -> Result<(Point, Vec2)> {
        self.source_frame(
            self.source_position(station, reverse),
            reverse,
            departing ^ reverse,
        )
    }

    pub(super) fn covers_turn(&self, width: f64) -> bool {
        (width - self.length).abs() <= (4. * f64::EPSILON * self.length).min(super::ACCURACY)
    }

    // Unwrap once for the incident visit, then split at the original
    // MoveTo. Whole-turn roundoff applies to width only, never position.
    pub(super) fn travel_ranges(&self, lo: Mileage, hi: Mileage) -> [(Mileage, Mileage); 2] {
        let zero = Mileage::from(0.);
        let empty = (zero, zero);
        if !self.closed {
            return [(lo, hi), empty];
        }
        let a = lo.wrapped(self.length);
        let b = hi.wrapped(self.length);
        if self.covers_turn(hi.difference(lo)) {
            [(a, self.length.into()), (zero, a)]
        } else if b < a {
            [(a, self.length.into()), (zero, b)]
        } else {
            [(a, b), empty]
        }
    }
}

fn check_straight_edge(edge: &super::Edge, expected: &mut Option<(Point, Vec2)>) -> bool {
    let Curve::Line(p, q, _) = edge.curve else {
        return false;
    };
    let dir = (q - p).normalize();
    if let Some((origin, first)) = *expected {
        dir == first && (q - origin).cross(first) == 0.
    } else {
        *expected = Some((p, dir));
        true
    }
}

// Q' is a positive multiple of P' on each admitted parallel. Test the
// whole intervening interval, never just the tangent of the next glyph.
impl Part {
    fn forward(&self, lo: Mileage, hi: Mileage, axis: Vec2) -> Result<bool> {
        if lo >= hi {
            return Ok(true);
        }
        let mut forward = true;
        for (start, end) in self.travel_ranges(lo, hi) {
            if !forward || start >= end {
                continue;
            }
            self.visit_interval(start, end, |curve, a, b| {
                if !forward {
                    return Ok(());
                }
                forward = match curve {
                    Curve::Line(start, end, _) => (*end - *start).dot(axis) > 0.,
                    Curve::Circle { sweep, .. } => {
                        (b - a) * sweep.abs() <= std::f64::consts::PI
                            && curve.sample(a)?.1.dot(axis) >= 0.
                            && curve.sample(b)?.1.dot(axis) >= 0.
                    }
                    Curve::Bezier { cubic, .. } => {
                        let v = cubic.deriv();
                        let delta = (v.p1 - v.p0).dot(axis);
                        let root = delta / (delta - (v.p2 - v.p1).dot(axis));
                        let positive = |t| v.eval(t).to_vec2().dot(axis) >= 0.;
                        positive(a) && positive(b) && (!(a < root && root < b) || positive(root))
                    }
                    Curve::Projected(span) => span.forward(a, b, axis)?,
                };
                Ok(())
            })?;
        }
        Ok(forward)
    }
}

// Sutherland-Hodgman in the pivot frame. The artificial sides are
// strictly outside the unit. Only real port edges can touch its ink.
fn trim(mask: &mut Option<UnitClip>, bounds: Rect, point: Point, inward: Vec2) -> Result<()> {
    let distance = |p: Point| (p - point).dot(inward);
    let mut result = BezPath::new();
    let initial;
    let source = if let Some(clip) = mask {
        &clip.0
    } else {
        initial = bounds.inflate(1., 1.).to_path(0.);
        &initial
    };
    for seg in source.segments() {
        let (a, b) = (seg.start(), seg.end());
        let (u, v) = (distance(a), distance(b));
        for p in [
            (u >= 0.).then_some(a),
            ((u >= 0.) != (v >= 0.)).then(|| a.lerp(b, u / (u - v))),
        ]
        .into_iter()
        .flatten()
        {
            if result.elements().is_empty() {
                result.move_to(p);
            } else {
                result.line_to(p);
            }
        }
    }
    if !result.elements().is_empty() {
        result.close_path();
        if !result.is_finite() {
            return Err(Error::Render(
                "non-finite pathtext port intersection".into(),
            ));
        }
        // Keep the area test local even for a far-away command pivot.
        if (kurbo::Affine::translate(-bounds.center().to_vec2()) * &result).area() == 0. {
            result = BezPath::new();
        }
    }
    *mask = Some(UnitClip(result));
    Ok(())
}
