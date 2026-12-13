//! One selected contour in page CSS coordinates. Keep exact curve primitives:
//! distance is never a fraction of the Bézier parameter or a screen chord.

mod breaks;
mod decoration;
pub(super) mod ink;
mod ports;
mod projected;

use crate::coordinates::{space::curve::CurveMap, Affine2D};
use projected::Source;
use std::{collections::HashMap, ops::Range, rc::Rc};

use super::{FrameContext, Transform2D};
use crate::elements::{ArcSegment, PathCommand};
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

#[derive(Clone)]
enum Curve {
    Projected(projected::Span),
    Line(Point, Point),
    // Length and regularity use the raised cubic. Retain the original
    // quadratic control for endpoint directions and the stroke degree.
    Bezier {
        cubic: CubicBez,
        quadratic: Option<Point>,
        // The original parameter interval survives regularity splits.
        domain: Range<f64>,
    },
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
    fn domain(&self) -> Range<f64> {
        match self {
            Self::Bezier { domain, .. } => domain.clone(),
            Self::Projected(span) => span.domain(),
            Self::Line(..) | Self::Circle { .. } => 0. ..1.,
        }
    }

    fn sample(&self, t: f64) -> Result<(Point, Vec2)> {
        Ok(match *self {
            Self::Projected(ref span) => return span.sample(t),
            Self::Line(a, b) => (a.lerp(b, t), (b - a).normalize()),
            Self::Bezier { cubic: c, .. } => (c.eval(t), cubic_direction(c, t)),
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
            Self::Bezier {
                cubic,
                quadratic: Some(control),
                domain,
            } => {
                // Raising the degree rounds a short handle at the scale
                // of the page coordinates. Do not turn that into a corner.
                let first = if domain.start == 0. && *control != cubic.p0 {
                    (*control - cubic.p0).normalize()
                } else {
                    cubic_direction(*cubic, 0.)
                };
                let last = if domain.end >= 1. && *control != cubic.p3 {
                    (cubic.p3 - *control).normalize()
                } else {
                    cubic_direction(*cubic, 1.)
                };
                Ok((first, last))
            }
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
            Self::Bezier { cubic: c, .. } => {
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

// A pen midpoint is a CSS distance plus a fraction of the measured
// length. Keep the latter separate: a knot shares part of that length.
#[derive(Clone, Copy)]
struct StationError {
    roundoff: f64,
    fraction: f64,
}

struct Edge {
    curve: Curve,
    start: f64,
    end: f64,
    // Cumulative length uncertainty at this knot, excluding inverse lookup.
    end_error: f64,
}

impl Edge {
    fn parameter(&self, station: f64, offset: f64) -> Result<f64> {
        self.curve
            .parameter(station - self.start, self.end - self.start, offset)
    }
}

#[derive(Default)]
pub(super) struct Part {
    pub(super) source_contour: usize,
    edges: Vec<Edge>,
    // Decorations may query this once per label on a shared contour.
    straight: std::cell::OnceCell<bool>,
    length: f64,
    // Carry low-order bits across the adaptive quadrature panels.
    length_residual: f64,
    closed: bool,
    // Work in the original direction. Reversing changes both the sign of
    // the normal and the distance lookup, never the chosen contour index.
    offset: f64,
}

impl Part {
    fn straight(&self) -> Result<bool> {
        if let Some(&straight) = self.straight.get() {
            return Ok(straight);
        }
        let Curve::Line(origin, next) = self.edges[0].curve else {
            return Ok(false);
        };
        let first = (next - origin).normalize();
        for edge in &self.edges {
            crate::operation::check()?;
            if !matches!(edge.curve, Curve::Line(a,b)
                if ((b-a).normalize() - first).hypot() <= 1e-10
                    && (b - origin).cross(first).abs() <= ACCURACY)
            {
                return Ok(*self.straight.get_or_init(|| false));
            }
        }
        Ok(*self.straight.get_or_init(|| true))
    }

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
                    self.push(Curve::Line(start, turn))?;
                    start = turn;
                }
            }
        }
        self.push(Curve::Line(start, curve.p3))
    }

    fn push(&mut self, curve: Curve) -> Result<()> {
        crate::operation::check()?;
        match curve {
            Curve::Line(a, b) if a == b => return Ok(()),
            Curve::Bezier { cubic: c, .. } if c.p0 == c.p1 && c.p1 == c.p2 && c.p2 == c.p3 => {
                return Ok(())
            }
            Curve::Bezier {
                cubic: c,
                quadratic,
                ref domain,
            } => {
                // Even a regular collinear cubic can have nonuniform speed.
                // Exact line lookup keeps every station on one pen frame,
                // instead of comparing independently rounded inversions.
                if *domain == (0. ..1.) {
                    if let Some(velocity) = linear_velocity(c) {
                        return self.push_linear(c, velocity);
                    }
                }
                if !regular(c, self.offset) {
                    // At most 32 dyadic subdivisions of the original command.
                    if domain.end - domain.start <= 2_f64.powi(-32) {
                        return Err(Error::Render(
                            "cannot establish a regular pathtext tangent or offset near a cusp"
                                .into(),
                        ));
                    }
                    let (a, b) = c.subdivide();
                    let mid = domain.start.midpoint(domain.end);
                    let child = |cubic, domain| Curve::Bezier {
                        cubic,
                        quadratic,
                        domain,
                    };
                    self.push(child(a, domain.start..mid))?;
                    return self.push(child(b, mid..domain.end));
                }
            }
            _ => (),
        }
        let step = curve.length(1., self.offset)? + self.length_residual;
        let end = self.length + step;
        if matches!(curve, Curve::Projected(_)) && end.next_up() - end > ACCURACY {
            return Err(Error::Render(
                "projected station loses CSS precision".into(),
            ));
        }
        self.length_residual = if matches!(curve, Curve::Projected(_)) {
            step - (end - self.length)
        } else {
            0.
        };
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
        // Analytical distances only incur arithmetic roundoff. Track the
        // discarded low part of each addition rather than charging the
        // entire accumulated length for every edge.
        let lost = (self.length.max(step) - end) + self.length.min(step);
        let integration = match &curve {
            Curve::Line(..) | Curve::Circle { .. } => 0.,
            Curve::Bezier { .. } => ACCURACY,
            Curve::Projected(span) => span.length_error(),
        };
        let end_error = self.edges.last().map_or(0., |e| e.end_error)
            + lost.abs()
            + 4. * f64::EPSILON * step
            + integration;
        self.edges.push(Edge {
            end_error,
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

    fn edge_at(&self, station: f64) -> usize {
        self.edges
            .partition_point(|e| e.end < station)
            .min(self.edges.len() - 1)
    }

    // The station may have been reconstructed from a pen interval, wrapped
    // or reflected. Only compare incident limits at knots still reachable
    // within those errors. An interior derivative is not a one-sided limit.
    fn check_tangent(
        &self,
        station: f64,
        s: f64,
        reverse: bool,
        mut error: StationError,
    ) -> Result<()> {
        let last = self.edges.last().expect("measured part");
        // A valid pen frame lies at most one turn outside the base lap.
        if self.closed && !(0. ..self.length).contains(&station) {
            error.fraction -= station.signum();
            error.roundoff += f64::EPSILON * self.length;
        }
        if reverse {
            error.fraction = 1. - error.fraction;
            error.roundoff += f64::EPSILON * self.length;
        }
        // For L = prefix + suffix, the displacement from the knot has
        // coefficients (f - 1) and f. In particular a reversed pixel
        // station only depends on the suffix, not on earlier quadrature.
        let radius = |prefix: f64| {
            error.roundoff
                + (1. - error.fraction).abs() * prefix
                + error.fraction.abs() * (last.end_error - prefix)
        };
        let check = |before: &Edge, after: &Edge| -> Result<()> {
            let incoming = before.curve.ends()?.1;
            let outgoing = after.curve.ends()?.0;
            // Compare normalized directions at floating-point precision,
            // not with a tolerance measured in CSS pixels.
            if (incoming - outgoing).hypot() > 32. * f64::EPSILON {
                return Err(direction_error().with_prefix(&format!("station {station}")));
            }
            Ok(())
        };
        if self.closed && (s <= radius(0.) || self.length - s <= radius(last.end_error)) {
            check(last, &self.edges[0])?;
        }
        // Include both ends of a short edge, even when one join is smooth.
        let reach = radius(0.).max(radius(last.end_error));
        let first = self.edges.partition_point(|e| e.end < s - reach);
        for pair in self.edges[first..].windows(2) {
            let knot = &pair[0];
            if knot.end > s + reach {
                break;
            }
            crate::operation::check()?;
            if (s - knot.end).abs() <= radius(knot.end_error) {
                check(knot, &pair[1])?;
            }
        }
        Ok(())
    }

    fn sample(
        &self,
        station: f64,
        reverse: bool,
        uncertainty: Option<StationError>,
    ) -> Result<(Point, Vec2)> {
        let s = if self.closed {
            station.rem_euclid(self.length)
        } else {
            station
        };
        let s = if reverse { self.length - s } else { s };
        if let Some(error) = uncertainty {
            self.check_tangent(station, s, reverse, error)?;
        }
        let edge = &self.edges[self.edge_at(s)];
        let t = edge.parameter(s, self.offset)?;
        let (point, tangent) = edge.curve.sample(t)?;
        self.frame(point, tangent, reverse)
    }

    fn frame(&self, point: Point, tangent: Vec2, reverse: bool) -> Result<(Point, Vec2)> {
        let q = point + left(tangent) * self.offset;
        if !q.is_finite() || !tangent.is_finite() {
            return Err(direction_error());
        }
        Ok((q, if reverse { -tangent } else { tangent }))
    }
}

/// One signed, source-direction parallel of an affine carrier. A stricter
/// curvature bound may subdivide any P edge further on Q. Keep the parent
/// rather than pairing edge ordinals or comparing page coordinates.
pub(super) struct Offset {
    pub(super) part: Part,
    parents: Vec<usize>,
}

impl Offset {
    pub(super) fn new(source: &Part, offset: f64) -> Result<Self> {
        let mut part = Part {
            source_contour: source.source_contour,
            closed: source.closed,
            offset,
            ..Part::default()
        };
        let mut parents = Vec::new();
        for (index, edge) in source.edges.iter().enumerate() {
            crate::operation::check()?;
            match &edge.curve {
                Curve::Projected(span) => span.refine(&mut part)?,
                curve => part.push(curve.clone())?,
            }
            let count = part.edges.len() - parents.len();
            if count == 0 {
                return Err(direction_error());
            }
            parents
                .try_reserve(count)
                .map_err(|_| Error::Render("offset edge allocation failed".into()))?;
            parents.resize(part.edges.len(), index);
        }
        Ok(Self {
            part: part.finish()?,
            parents,
        })
    }

    /// Invert on Q, transfer that exact subparameter to its occurrence
    /// on P, then measure P. Keep shared knots and both lap ends exact.
    pub(super) fn source_station(&self, source: &Part, station: f64) -> Result<f64> {
        if station <= 0. {
            return Ok(0.);
        }
        if station >= self.part.length {
            return Ok(source.length);
        }
        let index = self.part.edge_at(station);
        let q = &self.part.edges[index];
        let p = &source.edges[self.parents[index]];
        let u = q.parameter(station, self.part.offset)?;
        let inner = q.curve.domain();
        let outer = p.curve.domain();
        // Work relative to the parent's origin even for very narrow panels.
        let t = ((inner.start - outer.start) + u * (inner.end - inner.start))
            / (outer.end - outer.start);
        if t <= 0. {
            return Ok(p.start);
        }
        if t >= 1. {
            return Ok(p.end);
        }
        let s = p.start + p.curve.length(t, 0.)?;
        if !s.is_finite() || s <= p.start || s >= p.end {
            return Err(Error::Render(
                "pathtext gap loses source station precision".into(),
            ));
        }
        Ok(s)
    }
}

fn circle(segment: ArcSegment, map: &CurveMap) -> Result<Option<Curve>> {
    let [a, b, c, d, _, _] = map.before.coeffs();
    let sx = map.conversion(0).map_or(1., |(s, _)| s);
    let sy = map.conversion(1).map_or(1., |(s, _)| s);
    let linear = Affine2D::matrix(a / sx, b / sy, c / sx, d / sy, 0., 0.)?;
    let [a, b, c, d, _, _] = linear.then(map.after)?.coeffs();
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

// A bare arc starts a contour, but one inside an open contour includes
// its connector. Keep indices in the original command array.
pub(super) fn contours(
    commands: &[PathCommand],
) -> impl Iterator<Item = Result<std::ops::Range<usize>>> + '_ {
    let mut start = 0;
    std::iter::from_fn(move || {
        if start == commands.len() {
            return None;
        }
        let first = start;
        while start < commands.len() {
            if let Err(e) = crate::operation::check() {
                return Some(Err(e));
            }
            let cmd = commands[start];
            if start > first && matches!(cmd, PathCommand::MoveTo(..)) {
                break;
            }
            start += 1;
            if matches!(cmd, PathCommand::Close) {
                break;
            }
        }
        Some(Ok(first..start))
    })
}

pub(super) fn has_arc(commands: &[PathCommand]) -> bool {
    commands
        .iter()
        .any(|c| matches!(c, PathCommand::Arc(s) if !Source::Arc(*s).empty()))
}

impl Part {
    fn whole(
        &mut self,
        commands: &[PathCommand],
        base: usize,
        map: &Rc<CurveMap>,
        native: &impl Fn(Point) -> Result<Point>,
    ) -> Result<()> {
        self.closed = walk(commands, base, |index, source| {
            breaks::Piece::whole(source, index).visit(map, |s, cell| {
                push_source(self, s, map, index, cell, native)
            })
        })?;
        Ok(())
    }

    /// Native affine controls are already in CSS except on an arc
    /// contour: its unwrapped source, not the paint cubics, owns travel.
    pub(super) fn affine_contour(
        source_contour: usize,
        projected: &[PathCommand],
        arc_source: Option<(usize, &[PathCommand])>,
        map: &Rc<CurveMap>,
    ) -> Result<Self> {
        let mut part = Self {
            source_contour,
            ..Self::default()
        };
        if let Some((base, commands)) = arc_source {
            // Bound range reduction and output subdivision for circular
            // images too, before expanding an unwrapped sweep.
            for (i, cmd) in commands.iter().enumerate() {
                if let PathCommand::Arc(arc) = cmd {
                    Source::Arc(*arc)
                        .check_angle()
                        .map_err(|e| e.with_prefix(&format!("command {}", base + i)))?;
                }
            }
            part.whole(commands, base, map, &|p| {
                map.point(p.into()).map(Point::from)
            })?;
        } else {
            part.whole(projected, 0, map, &Ok)?;
        }
        part.finish()
    }

    fn finish(self) -> Result<Self> {
        let Some((first, last)) = self.edges.first().zip(self.edges.last()) else {
            return Err(direction_error());
        };
        if self.closed {
            self.validate_join(&last.curve, &first.curve)?;
        }
        Ok(self)
    }

    pub(super) fn length(&self) -> f64 {
        self.length
    }

    pub(super) fn is_closed(&self) -> bool {
        self.closed
    }

    /// Restrict in original traversal order. Both decoration sides and
    /// carrier cuts use the same parameters as the measured baseline.
    fn visit_interval(
        &self,
        a: f64,
        b: f64,
        mut visit: impl FnMut(&Curve, f64, f64) -> Result<()>,
    ) -> Result<()> {
        let index = self.edges.partition_point(|e| e.end <= a);
        for edge in self.edges[index..].iter().take_while(|e| e.start < b) {
            crate::operation::check()?;
            visit(
                &edge.curve,
                edge.parameter(a, self.offset)?,
                edge.parameter(b, self.offset)?,
            )?;
        }
        Ok(())
    }

    pub(super) fn append_stroke(
        &self,
        path: &mut kurbo::BezPath,
        a: f64,
        b: f64,
        paint: Option<(&ink::Run, &[PathCommand])>,
    ) -> Result<()> {
        let mut append = |lo: f64, hi: f64| {
            if lo >= hi {
                return Ok(());
            }
            if let Some((run, commands)) = paint {
                return run.append(self, commands, path, lo, hi);
            }
            self.visit_interval(lo, hi, |curve, t0, t1| {
                if path.is_empty() {
                    path.move_to(curve.sample(t0)?.0);
                }
                curve.append_offset(t0, t1, 0., path)
            })
        };
        if self.closed && a > b {
            // The suffix and prefix share a single MoveTo and seam join.
            append(a, self.length)?;
            append(0., b)
        } else {
            append(a, b)
        }
    }
}

impl Source {
    fn empty(self) -> bool {
        match self {
            Self::Line(a, b) => a == b,
            Self::Quad(q) => q.p0 == q.p1 && q.p1 == q.p2,
            Self::Cubic(c) => c.p0 == c.p1 && c.p1 == c.p2 && c.p2 == c.p3,
            Self::Arc(s) => s.radius() == 0. || s.sweep_radians() == 0.,
        }
    }
}

fn push_source(
    part: &mut Part,
    source: Source,
    map: &Rc<CurveMap>,
    index: usize,
    cell: projected::Cell,
    native: &impl Fn(Point) -> Result<Point>,
) -> Result<()> {
    match source {
        s if s.empty() => Ok(()),
        Source::Line(a, b) if map.affine() => part.push(Curve::Line(native(a)?, native(b)?)),
        Source::Quad(q) if map.affine() => {
            let q = kurbo::QuadBez::new(native(q.p0)?, native(q.p1)?, native(q.p2)?);
            part.push(Curve::Bezier {
                cubic: q.raise(),
                quadratic: Some(q.p1),
                domain: 0. ..1.,
            })
        }
        Source::Cubic(c) if map.affine() => part.push(Curve::Bezier {
            cubic: CubicBez::new(native(c.p0)?, native(c.p1)?, native(c.p2)?, native(c.p3)?),
            quadratic: None,
            domain: 0. ..1.,
        }),
        Source::Arc(s) if map.affine() => {
            if let Some(c) = circle(s, map)? {
                part.push(c)
            } else {
                projected::push(part, source, map, index, cell)
            }
        }
        _ => projected::push(part, source, map, index, cell),
    }
}

fn walk(
    commands: &[PathCommand],
    base: usize,
    mut visit: impl FnMut(usize, Source) -> Result<()>,
) -> Result<bool> {
    use PathCommand::{Arc, Close, CubicTo, LineTo, MoveTo, QuadTo};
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
    for (i, &cmd) in commands.iter().enumerate() {
        crate::operation::check()?;
        let index = base + i;
        let mut push =
            |source| visit(index, source).map_err(|e| e.with_prefix(&format!("command {index}")));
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
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn project(
    resolved: &super::ResolvedGuide<'_>,
    frame: &FrameContext<'_>,
) -> Result<Part> {
    Parts::new(resolved, frame)?
        .next(resolved, frame, resolved.guide.part)?
        .ok_or_else(direction_error)
}

/// Visit requested parts once in source order. Keep their identities so
/// placement can read them in logical text order, including repeat visits.
pub(super) fn project_parts(
    resolved: &super::ResolvedGuide<'_>,
    frame: &FrameContext<'_>,
    parts: &[usize],
) -> Result<HashMap<usize, Part>> {
    let mut order = crate::data::source::collect_source(parts.iter().copied().map(Ok))?;
    order.sort_unstable();
    order.dedup();
    let mut cursor = Parts::new(resolved, frame)?;
    let mut measured = HashMap::new();
    measured
        .try_reserve(order.len())
        .map_err(|_| Error::Render("pathtext part allocation failed".into()))?;
    for ordinal in order {
        crate::operation::check()?;
        let part = cursor
            .next(resolved, frame, ordinal)
            .map_err(|e| {
                let index = parts
                    .iter()
                    .position(|&p| p == ordinal)
                    .expect("requested part");
                e.with_prefix(&format!("line {}, part {ordinal}", index + 1))
            })?
            .expect("a missing requested part is an error");
        measured.insert(ordinal, part);
    }
    Ok(measured)
}

pub(super) struct Parts {
    map: Rc<CurveMap>,
    cursor: breaks::Cursor,
}

impl Parts {
    pub(super) fn new(
        resolved: &super::ResolvedGuide<'_>,
        frame: &FrameContext<'_>,
    ) -> Result<Self> {
        let map = resolved
            .transform
            .curve_map(frame, None)
            .map_err(|e| e.with_prefix("command 0"))?;
        Ok(Self {
            map: Rc::new(map),
            cursor: breaks::Cursor::default(),
        })
    }

    pub(super) fn next(
        &mut self,
        resolved: &super::ResolvedGuide<'_>,
        frame: &FrameContext<'_>,
        first: usize,
    ) -> Result<Option<Part>> {
        let tf = &resolved.transform;
        let map = &self.map;
        let Some(segment) = self.cursor.next(resolved, frame, map, first)? else {
            return Ok(None);
        };
        let mut part = Part {
            offset: resolved.guide.source_offset(),
            ..Part::default()
        };
        match segment {
            breaks::Segment::Cut(run) => {
                part.source_contour = resolved.geometry.source_contour(run.contour);
                part.closed = run.closed;
                run.visit(tf, frame, map, |_, trace| trace.measure(&mut part))?;
            }
            breaks::Segment::Whole(contour, range) => {
                part.source_contour = resolved.geometry.source_contour(contour);
                let commands = &resolved.geometry.path().commands()[range.clone()];
                // Arc joins and secondary bindings need the continuous component
                // map: point projection can also consult an unused primary axis.
                let continuous = map.uses_secondary() || has_arc(commands);
                let native = |p: Point| -> Result<Point> {
                    if continuous {
                        return map.point(p.into()).map(Point::from);
                    }
                    tf.resolve_css(p.into(), frame)
                        .map(Point::from)
                        .ok_or_else(|| Error::Render("cannot project pathtext coordinate".into()))
                };
                part.whole(commands, range.start, map, &native)?;
            }
        }
        Ok(Some(part.finish()?))
    }
}

// Limits are unwrapped in travel order. At a closed cut the two
// positions coincide, but their one-sided directions need not agree.
#[derive(Clone, Copy)]
struct Ports {
    limits: (f64, f64),
    frames: [(Point, Vec2); 2],
}

pub(super) struct Station<'a> {
    pub(super) source_contour: usize,
    part: &'a Part,
    pub(super) length: f64,
    pub(super) closed: bool,
    // Full station arithmetic belongs to the pen. Only its intersection
    // with the carrier can supply samples or reserve the stroke.
    pen: (f64, f64),
    uncertainty: StationError,
    pub(super) interval: (f64, f64),
    pub(super) pen_middle: Point,
    ports: Option<Ports>,
    pub(super) straight_clip: bool,
    pub(super) pen_tangent: Vec2,
    pub(super) samples: [Point; 3],
    pub(super) tangent: Vec2,
    pub(super) start_origin: Point,
    pub(super) start_tangent: Vec2,
    pub(super) flipped: bool,
}

impl Station<'_> {
    fn pen_stations(&self, start: f64, end: f64) -> (f64, f64) {
        if self.flipped {
            (self.pen.1 - end, self.pen.1 - start)
        } else {
            (self.pen.0 + start, self.pen.0 + end)
        }
    }

    pub(super) fn stations(&self, start: f64, end: f64) -> (f64, f64) {
        let (a, b) = self.pen_stations(start, end);
        if let Some(ports) = self.ports {
            let (lo, hi) = ports.limits;
            (a.clamp(lo, hi), b.clamp(lo, hi))
        } else {
            (a, b)
        }
    }

    pub(super) fn unit(&self, reverse: bool, a: f64, b: f64) -> Result<(Point, Vec2)> {
        let (start, end) = self.pen_stations(a, b);
        let (point, tangent) = self.part.pen_frame(
            start.midpoint(end),
            reverse,
            self.ports,
            Some(self.uncertainty),
        )?;
        Ok((point, if self.flipped { -tangent } else { tangent }))
    }
}

impl Part {
    // Only rigid pen frames may leave the chosen travel. Never feed an
    // extended distance to the inverse length, a stroke cut or a gap.
    fn pen_frame(
        &self,
        s: f64,
        reverse: bool,
        ports: Option<Ports>,
        uncertainty: Option<StationError>,
    ) -> Result<(Point, Vec2)> {
        if let Some(ports) = ports {
            let (lo, hi) = ports.limits;
            if s <= lo || s >= hi {
                let (p, t) = ports.frames[usize::from(s >= hi)];
                let point = p + t * (s - s.clamp(lo, hi));
                if !point.is_finite() {
                    return Err(direction_error());
                }
                return Ok((point, t));
            }
        }
        // Without an upright decision the common pivot is only a
        // coordinate origin. A corner between units is admissible.
        self.sample(s, reverse, uncertainty)
    }

    fn start_frame(
        &self,
        pen: (f64, f64),
        reverse: bool,
        ports: Option<Ports>,
        flipped: bool,
    ) -> Result<(Point, Vec2)> {
        let s = if flipped { pen.1 } else { pen.0 };
        let (point, tangent) = if let Some(ports) = ports {
            let (lo, hi) = ports.limits;
            if s <= lo || s >= hi {
                let (p, t) = ports.frames[usize::from(s >= hi)];
                let point = p + t * (s - s.clamp(lo, hi));
                if !point.is_finite() {
                    return Err(direction_error());
                }
                (point, t)
            } else {
                self.side_frame(s, reverse, !flipped)?
            }
        } else {
            self.side_frame(s, reverse, !flipped)?
        };
        Ok((point, if flipped { -tangent } else { tangent }))
    }
}

/// The assignment and final interval belong to the same measured Q.
pub(super) struct Window {
    anchor: f64,
    fraction: f64,
    factor: f64,
    pub(super) available: f64,
}

impl Window {
    pub(super) fn new(guide: &super::PathTextGuide, part: &Part) -> Result<Self> {
        if part.edges.is_empty() {
            return Err(direction_error());
        }
        let length = part.length;
        let factor = match guide.align {
            PathAlign::Start => 0.,
            PathAlign::Center => 0.5,
            PathAlign::End => 1.,
        };
        let (anchor, fraction) = match guide.at.unwrap_or(PathStation::Fraction(factor)) {
            PathStation::Px(s) => (s, 0.),
            PathStation::Fraction(f) => (f * length, f),
        };
        if anchor > length {
            return Err(Error::Render(
                format!(
                    "source contour {}: pathtext station {anchor} outside [0, {length}] CSS px",
                    part.source_contour
                )
                .into(),
            ));
        }
        // Intersect s - fA >= 0 and s + (1-f)A <= L. A closed
        // traversal may cross the seam, but can consume only one turn.
        let available = if part.closed {
            length
        } else {
            match guide.align {
                PathAlign::Start => length - anchor,
                PathAlign::Center => 2. * anchor.min(length - anchor),
                PathAlign::End => anchor,
            }
        };
        Ok(Self {
            anchor,
            fraction,
            factor,
            available,
        })
    }

    pub(super) fn locate<'a>(
        self,
        guide: &super::PathTextGuide,
        part: &'a Part,
        advance: f64,
        clip: bool,
    ) -> Result<Station<'a>> {
        let Self { anchor, factor, .. } = self;
        let length = part.length;
        let start = anchor - factor * advance;
        let end = anchor + (1. - factor) * advance;
        let pen = (start, end);
        let ports = if clip {
            let limits = if part.closed {
                (anchor - factor * length, anchor + (1. - factor) * length)
            } else {
                (0., length)
            };
            if [start, end, length, limits.0, limits.1]
                .iter()
                .any(|s| s.abs().next_up() - s.abs() > ACCURACY)
            {
                return Err(Error::Render(
                    "clipped pathtext station loses CSS precision".into(),
                ));
            }
            let frames = if part.closed {
                part.cut_frames(limits.0, guide.reverse)?
            } else {
                [
                    part.sample(0., guide.reverse, None)?,
                    part.sample(length, guide.reverse, None)?,
                ]
            };
            Some(Ports { limits, frames })
        } else {
            None
        };
        let (start, end) = match ports {
            Some(p) if part.closed => p.limits,
            Some(p) => (start.max(p.limits.0), end.min(p.limits.1)),
            None => pen,
        };
        // Allow for the anchor, pen endpoint and unit midpoint arithmetic,
        // including cancellation when subtracting from the flipped pen end.
        let uncertainty = StationError {
            roundoff: 4. * f64::EPSILON * (anchor + advance),
            fraction: self.fraction,
        };
        let mid = start.midpoint(end);
        // A reporting sample at the opposite vertex is not a rigid frame.
        // The actual units still require unique interior tangents.
        let (middle, tangent) = if clip && part.closed {
            part.cut_frames(mid, guide.reverse)?[0]
        } else {
            let mut occupied = uncertainty;
            if clip {
                // A clamped endpoint is fixed at 0 or L, independently
                // of the pen anchor. Only the reporting midpoint changes.
                let a = if pen.0 < 0. { 0. } else { self.fraction };
                let b = if pen.1 > length { 1. } else { self.fraction };
                occupied.fraction = a.midpoint(b);
            }
            part.sample(mid, guide.reverse, Some(occupied))?
        };
        let straight_clip = clip && !part.closed && part.straight()?;
        let (pen_middle, pen_tangent) = if straight_clip {
            // Extend only the rigid pen frame, never the route. In particular
            // an off-centre anchor does not recenter the surviving ink.
            (
                part.sample(anchor, guide.reverse, None)?.0 + tangent * ((0.5 - factor) * advance),
                tangent,
            )
        } else if clip {
            part.pen_frame(
                pen.0.midpoint(pen.1),
                guide.reverse,
                ports,
                (!part.closed || guide.upright).then_some(uncertainty),
            )?
        } else {
            (middle, tangent)
        };
        let flipped = guide.upright && pen_tangent.x < -1e-12;
        let (start_origin, start_tangent) = part.start_frame(pen, guide.reverse, ports, flipped)?;
        let [first, last] = if let Some(p) = ports.filter(|_| part.closed) {
            p.frames.map(|f| f.0)
        } else {
            [
                part.sample(start, guide.reverse, None)?.0,
                part.sample(end, guide.reverse, None)?.0,
            ]
        };
        Ok(Station {
            source_contour: part.source_contour,
            length,
            closed: part.closed,
            pen,
            uncertainty,
            pen_middle,
            pen_tangent,
            straight_clip,
            ports,
            interval: (start, end),
            samples: [first, middle, last],
            tangent,
            start_origin,
            start_tangent,
            flipped,
            part,
        })
    }
}
