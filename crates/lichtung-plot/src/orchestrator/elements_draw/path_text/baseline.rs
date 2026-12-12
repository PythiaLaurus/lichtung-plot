//! One selected contour in page CSS coordinates. Keep exact curve primitives:
//! distance is never a fraction of the Bézier parameter or a screen chord.

mod decoration;
mod projected;

use crate::coordinates::space::curve::CurveMap;
use projected::Source;
use std::rc::Rc;

use super::{FrameContext, Transform2D};
use crate::elements::{ArcSegment, PathCommand, PathTextGuide};
use crate::text::{PathAlign, PathStation};
use crate::{Error, Result};
use kurbo::{CubicBez, ParamCurve, ParamCurveArclen, ParamCurveDeriv, Point, Vec2};

const ACCURACY: f64 = 1e-7;

fn left(t: Vec2) -> Vec2 {
    Vec2::new(t.y, -t.x)
}

fn direction_error() -> Error {
    Error::Render("no unique pathtext tangent; choose a regular part or move the station".into())
}

enum Curve {
    Projected(projected::Span),
    Line(Point, Point),
    Bezier(CubicBez),
    Circle {
        center: Point,
        radial: Vec2,
        sweep: f64,
    },
}

fn cubic_direction(c: CubicBez, t: f64) -> Vec2 {
    // Repeated endpoint controls still have a one-sided direction.
    let v = if t == 0. {
        [c.p1 - c.p0, c.p2 - c.p0, c.p3 - c.p0]
            .into_iter()
            .find(|v| *v != Vec2::ZERO)
            .unwrap_or_default()
    } else if t >= 1. {
        [c.p3 - c.p2, c.p3 - c.p1, c.p3 - c.p0]
            .into_iter()
            .find(|v| *v != Vec2::ZERO)
            .unwrap_or_default()
    } else {
        c.deriv().eval(t).to_vec2()
    };
    v.normalize()
}

impl Curve {
    fn sample(&self, t: f64) -> Result<(Point, Vec2)> {
        Ok(match *self {
            Self::Projected(ref span) => return span.sample(t),
            Self::Line(a, b) => (a.lerp(b, t), (b - a).normalize()),
            Self::Bezier(c) => (c.eval(t), cubic_direction(c, t)),
            Self::Circle {
                center,
                radial,
                sweep,
            } => {
                // Preserve an exact seam on integer turns, even for large radii.
                let (sin, cos) = ((t * sweep) % std::f64::consts::TAU).sin_cos();
                let r = radial * cos - left(radial) * sin;
                (center + r, -left(r.normalize()) * sweep.signum())
            }
        })
    }

    fn ends(&self) -> Result<(Vec2, Vec2)> {
        match self {
            Self::Projected(span) => Ok(span.ends()),
            _ => Ok((self.sample(0.)?.1, self.sample(1.)?.1)),
        }
    }

    // On a regular left offset Q' = (1 + d κ) P'. Each accepted Bézier
    // has a forward derivative cone and positive factor, so the signed
    // turning angle is unambiguous and gives the exact length correction.
    fn length(&self, t: f64, d: f64) -> Result<f64> {
        Ok(match *self {
            Self::Projected(ref span) => return span.length(t, d),
            Self::Line(a, b) => t * a.distance(b),
            Self::Circle { radial, sweep, .. } => {
                t * (radial.hypot() + d * sweep.signum()) * sweep.abs()
            }
            Self::Bezier(c) => {
                let length = c.subsegment(0. ..t).arclen(ACCURACY);
                if d == 0. {
                    return Ok(length);
                }
                let a = self.sample(0.)?.1;
                let b = self.sample(t)?.1;
                length + d * a.cross(b).atan2(a.dot(b))
            }
        })
    }

    fn parameter(&self, distance: f64, length: f64, d: f64) -> Result<f64> {
        if distance <= 0. {
            return Ok(0.);
        }
        if distance >= length {
            return Ok(1.);
        }
        if matches!(self, Self::Line(..) | Self::Circle { .. }) {
            return Ok(distance / length);
        }
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..64 {
            crate::operation::check()?;
            let t = f64::midpoint(lo, hi);
            let error = self.length(t, d)? - distance;
            if error.abs() <= ACCURACY {
                return Ok(t);
            }
            if error < 0. {
                lo = t;
            } else {
                hi = t;
            }
        }
        if let Self::Projected(span) = self {
            return Err(span.inverse_error());
        }
        Err(Error::Render(
            "pathtext inverse arc length did not converge".into(),
        ))
    }
}

// Bound P' and P'' using the convex hulls of their Bernstein controls.
// Split instead of trusting just a few curvature samples near a cusp.
fn regular(c: CubicBez, d: f64) -> bool {
    let axis = (c.p3 - c.p0).normalize();
    let velocity = [c.p1 - c.p0, c.p2 - c.p1, c.p3 - c.p2].map(|v| v * 3.);
    let mut lower = f64::INFINITY;
    for v in velocity {
        let forward = v.dot(axis);
        if !forward.is_finite() || (forward <= 0. && v != Vec2::ZERO) {
            return false;
        }
        lower = lower.min(forward);
    }
    if d == 0. {
        return true;
    }
    velocity.windows(2).all(|pair| {
        let acceleration = (pair[1] - pair[0]) * 2.;
        velocity.iter().all(|v| {
            let turn = d * v.cross(acceleration);
            turn >= 0. || lower.powi(3) + turn > 0.
        })
    })
}

// A cubic can stop without reversing only when its vector derivative has
// a double root. Then the entire curve is collinear. Work along the longest
// control edge (the endpoints can coincide), allowing for projection roundoff.
fn linear_velocity(c: CubicBez) -> Option<[f64; 3]> {
    let edges = [c.p1 - c.p0, c.p2 - c.p1, c.p3 - c.p2];
    let longest = edges
        .into_iter()
        .max_by(|a, b| a.hypot().total_cmp(&b.hypot()))?;
    let scale = longest.hypot();
    let axis = longest / scale;
    let magnitude = [c.p0, c.p1, c.p2, c.p3]
        .into_iter()
        .map(|p| p.x.abs().max(p.y.abs()))
        .fold(scale, f64::max);
    let roundoff = (16. * f64::EPSILON * magnitude).min(ACCURACY);
    edges
        .iter()
        .all(|v| axis.cross(*v).abs() <= roundoff)
        .then(|| edges.map(|v| axis.dot(v) / scale))
}

struct Edge {
    curve: Curve,
    start: f64,
    end: f64,
}

#[derive(Default)]
struct Part {
    edges: Vec<Edge>,
    length: f64,
    closed: bool,
    // Work in the original direction. Reversing changes both the sign of
    // the normal and the distance lookup, never the chosen contour index.
    offset: f64,
}

impl Part {
    // The scalar derivative in Bernstein form is proportional to
    // a(1-t)² + 2b(1-t)t + ct². Only simple interior roots split travel.
    // A repeated root has the same unit tangent on both sides; bisecting
    // around it instead can manufacture a reversed subpixel edge.
    fn push_linear(&mut self, curve: CubicBez, [a, b, c]: [f64; 3]) -> Result<()> {
        let mut start = curve.p0;
        if a.min(b).min(c) < 0. && b * b - a * c > 32. * f64::EPSILON * (b * b + (a * c).abs()) {
            for t in kurbo::common::solve_quadratic(a, 2. * (b - a), a - 2. * b + c) {
                if t > 0. && t < 1. {
                    let turn = curve.eval(t);
                    self.push(Curve::Line(start, turn), 0)?;
                    start = turn;
                }
            }
        }
        self.push(Curve::Line(start, curve.p3), 0)
    }

    fn push(&mut self, curve: Curve, depth: u8) -> Result<()> {
        crate::operation::check()?;
        match curve {
            Curve::Line(a, b) if a == b => return Ok(()),
            Curve::Bezier(c) if c.p0 == c.p1 && c.p1 == c.p2 && c.p2 == c.p3 => return Ok(()),
            Curve::Bezier(c) => {
                // Even a regular collinear cubic can have nonuniform speed.
                // Exact line lookup keeps every station on one pen frame,
                // instead of comparing independently rounded inversions.
                if depth == 0 {
                    if let Some(velocity) = linear_velocity(c) {
                        return self.push_linear(c, velocity);
                    }
                }
                if !regular(c, self.offset) {
                    if depth == 32 {
                        return Err(Error::Render(
                            "cannot establish a regular pathtext tangent or offset near a cusp"
                                .into(),
                        ));
                    }
                    let (a, b) = c.subdivide();
                    self.push(Curve::Bezier(a), depth + 1)?;
                    return self.push(Curve::Bezier(b), depth + 1);
                }
            }
            _ => (),
        }
        let end = self.length + curve.length(1., self.offset)?;
        if !end.is_finite() || end <= self.length {
            return Err(Error::Render(
                "degenerate or unrepresentable pathtext baseline length".into(),
            ));
        }
        if let Some(prev) = self.edges.last() {
            self.validate_join(&prev.curve, &curve)?;
        }
        self.edges
            .try_reserve(1)
            .map_err(|_| Error::Render("pathtext edge allocation failed".into()))?;
        self.edges.push(Edge {
            curve,
            start: self.length,
            end,
        });
        self.length = end;
        Ok(())
    }

    fn validate_join(&self, before: &Curve, after: &Curve) -> Result<()> {
        if self.offset != 0. && (before.ends()?.1 - after.ends()?.0).hypot() > 1e-9 {
            return Err(Error::Render(
                "normal_offset requires a smooth pathtext join".into(),
            ));
        }
        Ok(())
    }

    fn sample(&self, station: f64, reverse: bool, need_tangent: bool) -> Result<(Point, Vec2)> {
        let s = if self.closed {
            station.rem_euclid(self.length)
        } else {
            station
        };
        let s = if reverse { self.length - s } else { s };
        let index = self
            .edges
            .partition_point(|e| e.end < s)
            .min(self.edges.len() - 1);
        let edge = &self.edges[index];
        let t = edge
            .curve
            .parameter(s - edge.start, edge.end - edge.start, self.offset)?;
        let (point, tangent) = edge.curve.sample(t)?;
        if need_tangent {
            let neighbor = if (s - edge.end).abs() <= ACCURACY {
                self.edges
                    .get(index + 1)
                    .or_else(|| self.closed.then(|| &self.edges[0]))
                    .map(|e| e.curve.ends().map(|v| v.0))
                    .transpose()?
            } else if (s - edge.start).abs() <= ACCURACY {
                index
                    .checked_sub(1)
                    .or_else(|| self.closed.then(|| self.edges.len() - 1))
                    .map(|i| self.edges[i].curve.ends().map(|v| v.1))
                    .transpose()?
            } else {
                None
            };
            if neighbor.is_some_and(|v| (v - tangent).hypot() > 1e-7) {
                return Err(direction_error().with_prefix(&format!("station {station}")));
            }
        }
        let q = point + left(tangent) * self.offset;
        if !q.is_finite() || !tangent.is_finite() {
            return Err(direction_error());
        }
        Ok((q, if reverse { -tangent } else { tangent }))
    }
}

fn circle(segment: ArcSegment, map: &CurveMap) -> Result<Option<Curve>> {
    let [a, b, c, d, _, _] = map.before.then(map.after)?.coeffs();
    let u = Vec2::new(a, b) * segment.radius();
    let v = Vec2::new(c, d) * segment.radius();
    let radius = u.hypot();
    let roundoff = (32. * f64::EPSILON * radius).min(ACCURACY);
    if radius == 0.
        || (radius - v.hypot()).abs() > roundoff
        || u.normalize().dot(v).abs() > roundoff
    {
        return Ok(None);
    }
    let (sin, cos) = segment.start_radians().sin_cos();
    Ok(Some(Curve::Circle {
        center: map.point(segment.center())?.into(),
        radial: u * cos + v * sin,
        sweep: segment.sweep_radians() * u.cross(v).signum(),
    }))
}

// Select in declaration order, before reverse or projection. A bare arc
// starts a contour, but one inside an open contour includes its connector.
fn contour(guide: &PathTextGuide) -> Result<&[PathCommand]> {
    let commands = guide.path.commands();
    let mut start = 0;
    let mut ordinal = 0;
    for (index, command) in commands.iter().enumerate() {
        crate::operation::check()?;
        if matches!(command, PathCommand::MoveTo(..)) && index != start {
            if ordinal == guide.part {
                return Ok(&commands[start..index]);
            }
            ordinal += 1;
            start = index;
        }
        if matches!(command, PathCommand::Close) {
            if ordinal == guide.part {
                return Ok(&commands[start..=index]);
            }
            ordinal += 1;
            start = index + 1;
        }
    }
    if start < commands.len() && ordinal == guide.part {
        Ok(&commands[start..])
    } else {
        Err(Error::Render("missing pathtext part".into()))
    }
}

fn push_source(
    part: &mut Part,
    source: Source,
    map: &Rc<CurveMap>,
    index: usize,
    native: &impl Fn(Point) -> Result<Point>,
) -> Result<()> {
    match source {
        Source::Line(a, b) if a == b => Ok(()),
        Source::Cubic(c) if c.p0 == c.p1 && c.p1 == c.p2 && c.p2 == c.p3 => Ok(()),
        Source::Line(a, b) if map.affine() => part.push(Curve::Line(native(a)?, native(b)?), 0),
        Source::Quad(q) if map.affine() => part.push(
            Curve::Bezier(kurbo::QuadBez::new(native(q.p0)?, native(q.p1)?, native(q.p2)?).raise()),
            0,
        ),
        Source::Quad(q) if q.p0 == q.p1 && q.p1 == q.p2 => Ok(()),
        Source::Cubic(c) if map.affine() => part.push(
            Curve::Bezier(CubicBez::new(
                native(c.p0)?,
                native(c.p1)?,
                native(c.p2)?,
                native(c.p3)?,
            )),
            0,
        ),
        Source::Arc(s) if s.radius() == 0. || s.sweep_radians() == 0. => Ok(()),
        Source::Arc(s) if map.affine() => {
            if let Some(c) = circle(s, map)? {
                part.push(c, 0)
            } else {
                projected::push(part, source, map, index)
            }
        }
        // Endpoint repetitions can describe a source line with zero
        // endpoint speed. Reparameterize *before* nonlinear projection.
        Source::Quad(q) if q.p0 == q.p1 || q.p1 == q.p2 => {
            projected::push(part, Source::Line(q.p0, q.p2), map, index)
        }
        Source::Cubic(c)
            if (c.p0 == c.p1 && (c.p1 == c.p2 || c.p2 == c.p3))
                || (c.p1 == c.p2 && c.p2 == c.p3) =>
        {
            projected::push(part, Source::Line(c.p0, c.p3), map, index)
        }
        _ => projected::push(part, source, map, index),
    }
}

fn project(guide: &PathTextGuide, tf: &Transform2D, frame: &FrameContext<'_>) -> Result<Part> {
    use PathCommand::{Arc, Close, CubicTo, LineTo, MoveTo, QuadTo};
    let commands = contour(guide)?;
    let map = Rc::new(
        tf.curve_map(frame)
            .map_err(|e| e.with_prefix("command 0"))?,
    );
    let mut part = Part {
        offset: if guide.reverse {
            -guide.normal_offset
        } else {
            guide.normal_offset
        },
        ..Default::default()
    };
    let first: Point = match commands[0] {
        MoveTo(x, y) => (x, y).into(),
        Arc(s) => Source::Arc(s).point(0.),
        _ => {
            return Err(Error::Render(
                "pathtext contour needs an initial move or arc".into(),
            ))
        }
    };
    let mut start = first;
    // Preserve the native affine line/Bezier path. On an arc contour
    // joins must use the same continuous map as its analytic arc endpoints.
    let mut continuous = false;
    for cmd in commands {
        crate::operation::check()?;
        if let Arc(s) = cmd {
            if s.radius() > 0. && s.sweep_radians() != 0. {
                continuous = true;
                break;
            }
        }
    }
    let native = |p: Point| -> Result<Point> {
        if continuous {
            return map.point(p.into()).map(Point::from);
        }
        tf.resolve_css(p.into(), frame)
            .map(Point::from)
            .ok_or_else(|| Error::Render("cannot project pathtext coordinate".into()))
    };
    for (index, &cmd) in commands.iter().enumerate() {
        crate::operation::check()?;
        let mut push = |source| {
            push_source(&mut part, source, &map, index, &native)
                .map_err(|e| e.with_prefix(&format!("command {index}")))
        };
        let source = match cmd {
            MoveTo(..) => continue,
            LineTo(x, y) => Source::Line(start, (x, y).into()),
            QuadTo(x, y, u, v) => {
                Source::Quad(kurbo::QuadBez::new(start, (x, y).into(), (u, v).into()))
            }
            CubicTo(a, b, c, d, x, y) => Source::Cubic(CubicBez::new(
                start,
                (a, b).into(),
                (c, d).into(),
                (x, y).into(),
            )),
            Arc(s) => {
                let arc = Source::Arc(s);
                let anchor = arc.point(0.);
                if start != anchor {
                    push(Source::Line(start, anchor))?;
                }
                arc
            }
            Close => Source::Line(start, first),
        };
        start = source.point(1.);
        push(source)?;
        if matches!(cmd, Close) {
            part.closed = true;
            break;
        }
    }
    let Some((first, last)) = part.edges.first().zip(part.edges.last()) else {
        return Err(direction_error());
    };
    if part.closed {
        part.validate_join(&last.curve, &first.curve)?;
    }
    Ok(part)
}

pub(super) struct Station {
    part: Part,
    pub(super) length: f64,
    pub(super) closed: bool,
    pub(super) interval: (f64, f64),
    pub(super) samples: [Point; 3],
    pub(super) tangent: Vec2,
    pub(super) flipped: bool,
}

impl Station {
    fn stations(&self, start: f64, end: f64) -> (f64, f64) {
        if self.flipped {
            (self.interval.1 - end, self.interval.1 - start)
        } else {
            (self.interval.0 + start, self.interval.0 + end)
        }
    }

    pub(super) fn unit(
        &self,
        reverse: bool,
        start: f64,
        end: f64,
    ) -> Result<((f64, f64), Point, Vec2)> {
        let interval = self.stations(start, end);
        let (point, tangent) = self
            .part
            .sample(interval.0.midpoint(interval.1), reverse, true)?;
        Ok((
            interval,
            point,
            if self.flipped { -tangent } else { tangent },
        ))
    }
}

pub(super) fn locate(
    guide: &PathTextGuide,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    advance: f64,
) -> Result<Station> {
    let part = project(guide, tf, frame)?;
    let length = part.length;
    let factor = match guide.align {
        PathAlign::Start => 0.,
        PathAlign::Center => 0.5,
        PathAlign::End => 1.,
    };
    let anchor = match guide.at.unwrap_or(PathStation::Fraction(factor)) {
        PathStation::Px(s) => s,
        PathStation::Fraction(f) => f * length,
    };
    let start = anchor - factor * advance;
    let end = anchor + (1. - factor) * advance;
    if !end.is_finite()
        || anchor > length
        || advance > length
        || (!part.closed && (start < 0. || end > length))
    {
        return Err(Error::Render(format!("pathtext advance {advance} at {anchor} does not fit available length {length} CSS px").into()));
    }
    let (middle, tangent) = part.sample(start.midpoint(end), guide.reverse, true)?;
    let flipped = guide.upright && tangent.x < -1e-12;
    Ok(Station {
        length,
        closed: part.closed,
        interval: (start, end),
        samples: [
            part.sample(start, guide.reverse, false)?.0,
            middle,
            part.sample(end, guide.reverse, false)?.0,
        ],
        tangent,
        flipped,
        part,
    })
}
