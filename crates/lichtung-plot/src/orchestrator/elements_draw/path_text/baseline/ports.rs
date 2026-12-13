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

    /// Exact source-direction coordinate in `(0, self.length)` for a closed
    /// contour, or `None` when `station` lands strictly on the seam (`0 == length`).
    fn closed_source(&self, station: f64, reverse: bool) -> Option<(f64, f64)> {
        let rem = station % self.length;
        if rem > 0. {
            Some(if reverse {
                exact_sub(self.length, rem)
            } else {
                (rem, 0.)
            })
        } else if rem < 0. {
            Some(if reverse {
                (-rem, 0.)
            } else {
                exact_sub(self.length, -rem)
            })
        } else {
            None
        }
    }

    /// Exact one-sided frame in directed travel order without corner snapping.
    ///
    /// Only when the directed station lands strictly on an edge boundary (or the
    /// closed seam `0 == length`) does this choose the departing (`s + 0`) or
    /// arriving (`s - 0`) incident edge; any strictly interior station uses its
    /// actual edge's tangent. Open endpoints clamp to their unique incident edge.
    pub(super) fn side_frame(
        &self,
        station: f64,
        reverse: bool,
        departing: bool,
    ) -> Result<(Point, Vec2)> {
        let source_departing = departing ^ reverse;
        if self.closed {
            let Some((s, err)) = self.closed_source(station, reverse) else {
                let (p, t) = if source_departing {
                    self.edges[0].curve.sample(0.)?
                } else {
                    self.edges[self.edges.len() - 1].curve.sample(1.)?
                };
                return self.frame(p, t, reverse);
            };
            return self.interior_side_frame(s, err, reverse, source_departing);
        }

        if station <= 0. {
            let (p, t) = if reverse {
                self.edges[self.edges.len() - 1].curve.sample(1.)?
            } else {
                self.edges[0].curve.sample(0.)?
            };
            return self.frame(p, t, reverse);
        }
        if station >= self.length {
            let (p, t) = if reverse {
                self.edges[0].curve.sample(0.)?
            } else {
                self.edges[self.edges.len() - 1].curve.sample(1.)?
            };
            return self.frame(p, t, reverse);
        }
        let (s, err) = if reverse {
            exact_sub(self.length, station)
        } else {
            (station, 0.)
        };
        self.interior_side_frame(s, err, reverse, source_departing)
    }

    fn interior_side_frame(
        &self,
        s: f64,
        err: f64,
        reverse: bool,
        source_departing: bool,
    ) -> Result<(Point, Vec2)> {
        let index = self
            .edges
            .partition_point(|edge| cmp_exact(s, err, edge.end).is_gt())
            .min(self.edges.len() - 1);
        let edge = &self.edges[index];
        if cmp_exact(s, err, edge.start).is_eq() && index > 0 {
            let (p, t) = if source_departing {
                edge.curve.sample(0.)?
            } else {
                self.edges[index - 1].curve.sample(1.)?
            };
            return self.frame(p, t, reverse);
        }
        if cmp_exact(s, err, edge.end).is_eq() && index + 1 < self.edges.len() {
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
    /// edge(s) with no curve primitive and zero turn, using exact station bounds
    /// without corner snapping.
    pub(in super::super) fn straight_span(
        &self,
        interval: (f64, f64),
        reverse: bool,
    ) -> Result<bool> {
        let (start, end) = interval;
        if start >= end {
            return Ok(false);
        }
        let mut expected: Option<(Point, Vec2)> = None;
        if !self.closed {
            let lo = start.max(0.);
            let hi = end.min(self.length);
            if lo >= hi {
                return Ok(false);
            }
            let (src_lo, src_hi) = if reverse {
                (exact_sub(self.length, hi), exact_sub(self.length, lo))
            } else {
                ((lo, 0.), (hi, 0.))
            };
            return Ok(
                self.check_straight_source(src_lo, src_hi, &mut expected)? && expected.is_some()
            );
        }
        if end - start >= self.length {
            // A full closed turn cannot stay collinear in a single direction.
            return Ok(false);
        }
        let (src_lo, src_hi) = if reverse {
            (
                self.closed_source(end, true).unwrap_or((0., 0.)),
                self.closed_source(start, true).unwrap_or((self.length, 0.)),
            )
        } else {
            (
                self.closed_source(start, false).unwrap_or((0., 0.)),
                self.closed_source(end, false).unwrap_or((self.length, 0.)),
            )
        };
        let ok = if cmp_exp(src_lo, src_hi).is_lt() {
            self.check_straight_source(src_lo, src_hi, &mut expected)?
        } else {
            self.check_straight_source(src_lo, (self.length, 0.), &mut expected)?
                && self.check_straight_source((0., 0.), src_hi, &mut expected)?
        };
        Ok(ok && expected.is_some())
    }

    fn check_straight_source(
        &self,
        lo: (f64, f64),
        hi: (f64, f64),
        expected: &mut Option<(Point, Vec2)>,
    ) -> Result<bool> {
        if !cmp_exp(lo, hi).is_lt() {
            return Ok(true);
        }
        let index = self
            .edges
            .partition_point(|e| !cmp_exact(lo.0, lo.1, e.end).is_lt());
        for edge in self.edges[index..]
            .iter()
            .take_while(|e| cmp_exact(hi.0, hi.1, e.start).is_gt())
        {
            crate::operation::check()?;
            if !check_straight_edge(edge, expected) {
                return Ok(false);
            }
        }
        Ok(true)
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

/// Error-free subtraction `a - b = s + err` for finite `0.0 <= b <= a`.
fn exact_sub(a: f64, b: f64) -> (f64, f64) {
    let s = a - b;
    let err = (a - s) - b;
    (s, err)
}

/// Exact ordering of an error-free expansion `(s, err)` (`s = rn(s + err)`)
/// against a finite `f64` value `x`.
fn cmp_exact(s: f64, err: f64, x: f64) -> std::cmp::Ordering {
    cmp_exp((s, err), (x, 0.))
}

/// Exact ordering of two round-to-nearest-even expansions `(s, err)`.
fn cmp_exp(lhs: (f64, f64), rhs: (f64, f64)) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if lhs.0 < rhs.0 {
        Ordering::Less
    } else if lhs.0 > rhs.0 {
        Ordering::Greater
    } else if lhs.1 < rhs.1 {
        Ordering::Less
    } else if lhs.1 > rhs.1 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

fn check_straight_edge(edge: &super::Edge, expected: &mut Option<(Point, Vec2)>) -> bool {
    let Curve::Line(p, q) = edge.curve else {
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
