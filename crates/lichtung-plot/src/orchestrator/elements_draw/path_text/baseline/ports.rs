//! A terminal normal cuts just the visit incident on that end. Follow Q
//! only while its projection on the endpoint tangent increases. Once the
//! route turns back, even a coincident later pass owns a different frame.

use super::{Curve, Part, Station};
use crate::layout::text::{
    path::{PathPlan, TravelClip, UnitClip},
    TextLinePlan,
};
use crate::{Error, Result};
use kurbo::{BezPath, ParamCurve, ParamCurveDeriv, Point, Rect, Shape, Vec2};

impl Station<'_> {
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
        let source = |s| if reverse { self.length - s } else { s };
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
                let s = source(lo.midpoint(hi).clamp(first, last));
                if !self.part.forward(prior.min(s), prior.max(s), axis)? {
                    // A single rigid unit spanning a turn and the port
                    // cannot be assigned two different visits.
                    if (tail && hi > last) || (!tail && lo < first) {
                        return Err(Error::Render(format!(
                            "pathtext unit {lo}..{hi} turns back before clip port {end}; cannot establish a local cut"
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
    fn station_roundoff(&self) -> f64 {
        (4. * f64::EPSILON * self.length).min(super::ACCURACY)
    }

    // Resolve one occurrence by mileage, never by searching for the
    // nearest page point. Unwrapping and reflecting can move an exact
    // vertex by a few ulps; avoid a tiny edge on the wrong side.
    fn wrapped(&self, station: f64) -> f64 {
        let s = station.rem_euclid(self.length);
        let edge = &self.edges[self.edge_at(s)];
        let tolerance = self.station_roundoff();
        if (s - edge.start).abs() <= tolerance {
            edge.start
        } else if (s - edge.end).abs() <= tolerance {
            if edge.end >= self.length {
                0.
            } else {
                edge.end
            }
        } else {
            s
        }
    }

    /// Departing, then arriving, in directed travel order.
    pub(super) fn cut_frames(&self, station: f64, reverse: bool) -> Result<[(Point, Vec2); 2]> {
        let s = self.wrapped(if reverse {
            self.length - station
        } else {
            station
        });
        let outgoing = self.edges.partition_point(|e| e.end <= s);
        let edge = &self.edges[outgoing];
        if s > edge.start {
            let (p, t) = edge.curve.sample(edge.parameter(s, self.offset)?)?;
            return Ok([self.frame(p, t, reverse)?; 2]);
        }
        let incoming = outgoing.checked_sub(1).unwrap_or(self.edges.len() - 1);
        let (p, t) = edge.curve.sample(0.)?;
        let (_, u) = self.edges[incoming].curve.sample(1.)?;
        let mut frames = [self.frame(p, t, reverse)?, self.frame(p, u, reverse)?];
        if reverse {
            frames.reverse();
        }
        Ok(frames)
    }

    /// One-sided frame in directed travel order. At a corner vertex, selects
    /// the departing (`s + eps`) or arriving (`s - eps`) travel side; open
    /// endpoints clamp to their unique incident edge.
    pub(super) fn side_frame(
        &self,
        station: f64,
        reverse: bool,
        departing: bool,
    ) -> Result<(Point, Vec2)> {
        if self.closed {
            let frames = self.cut_frames(station, reverse)?;
            return Ok(frames[usize::from(!departing)]);
        }
        let s = if reverse {
            self.length - station
        } else {
            station
        };
        let source_departing = departing ^ reverse;
        let tolerance = self.station_roundoff();
        if s <= tolerance {
            let (p, t) = self.edges[0].curve.sample(0.)?;
            return self.frame(p, t, reverse);
        }
        if s >= self.length - tolerance {
            let (p, t) = self.edges[self.edges.len() - 1].curve.sample(1.)?;
            return self.frame(p, t, reverse);
        }
        let index = self.edge_at(s);
        let edge = &self.edges[index];
        if (s - edge.start).abs() <= tolerance && index > 0 {
            let (p, t) = if source_departing {
                edge.curve.sample(0.)?
            } else {
                self.edges[index - 1].curve.sample(1.)?
            };
            return self.frame(p, t, reverse);
        }
        if (s - edge.end).abs() <= tolerance && index + 1 < self.edges.len() {
            let (p, t) = if source_departing {
                self.edges[index + 1].curve.sample(0.)?
            } else {
                edge.curve.sample(1.)?
            };
            return self.frame(p, t, reverse);
        }
        let t = edge.parameter(s, self.offset)?;
        let (p, dir) = edge.curve.sample(t)?;
        self.frame(p, dir, reverse)
    }

    /// Whether the occupied travel interval lies solely along collinear `Curve::Line`
    /// edge(s) with no curve primitive and zero turn.
    pub(in super::super) fn straight_span(
        &self,
        interval: (f64, f64),
        reverse: bool,
    ) -> Result<bool> {
        let (start, end) = interval;
        if start >= end {
            return Ok(false);
        }
        let (lo, hi) = if reverse {
            (self.length - end, self.length - start)
        } else {
            (start, end)
        };
        let mut expected: Option<(Point, Vec2)> = None;
        let mut straight = true;
        for (a, b) in self.travel_ranges(lo, hi) {
            if !straight || a >= b {
                continue;
            }
            self.visit_interval(a, b, |curve, _, _| {
                if !straight {
                    return Ok(());
                }
                let Curve::Line(p, q) = *curve else {
                    straight = false;
                    return Ok(());
                };
                let dir = (q - p).normalize();
                if let Some((origin, first)) = expected {
                    if dir != first || (q - origin).cross(first) != 0. {
                        straight = false;
                    }
                } else {
                    expected = Some((p, dir));
                }
                Ok(())
            })?;
        }
        Ok(straight && expected.is_some())
    }

    pub(super) fn covers_turn(&self, width: f64) -> bool {
        (width - self.length).abs() <= self.station_roundoff()
    }

    // One interval in increasing source order, possibly crossing the
    // original MoveTo. Keep the same cut parameters for both sides.
    pub(super) fn travel_ranges(&self, lo: f64, hi: f64) -> [(f64, f64); 2] {
        if !self.closed {
            return [(lo, hi), (0., 0.)];
        }
        let a = self.wrapped(lo);
        let b = self.wrapped(hi);
        if self.covers_turn(hi - lo) {
            [(a, self.length), (0., a)]
        } else if b < a {
            [(a, self.length), (0., b)]
        } else {
            [(a, b), (0., 0.)]
        }
    }
}

// Q' is a positive multiple of P' on each admitted parallel. Test the
// whole intervening interval, never just the tangent of the next glyph.
impl Part {
    fn forward(&self, lo: f64, hi: f64, axis: Vec2) -> Result<bool> {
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
                    Curve::Line(start, end) => (*end - *start).dot(axis) > 0.,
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
