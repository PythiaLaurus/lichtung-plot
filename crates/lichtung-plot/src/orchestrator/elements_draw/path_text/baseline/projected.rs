//! Parametric projection of one source command. Never differentiate quantized
//! screen points. Bound derivatives on the entire interval before accepting a
//! quadrature panel, a regular offset or a cubic edge of a decoration.

mod jet;
mod line;
pub(super) use line::{axial, same_direction};

use super::{endpoint_velocity, left, Curve, Factor, Part, ACCURACY};
use crate::coordinates::{space::curve::CurveMap, Affine2D, AxisScale};
use crate::elements::{ArcSegment, PathCommand};
use crate::numeric::interval::Interval as I;
use crate::{Error, Result};
use jet::{exact, Jet};
use kurbo::{BezPath, CubicBez, ParamCurve, Point, Vec2};
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(super) enum Source {
    Line(Point, Point),
    Quad(kurbo::QuadBez),
    Cubic(CubicBez),
    Arc(ArcSegment),
}

impl Source {
    pub(super) fn check_angle(self) -> Result<()> {
        if let Self::Arc(s) = self {
            if s.start_radians().abs() + s.sweep_radians().abs() > 4096. {
                return Err(Error::Render(
                    "cannot bound projected arc angle reduction at t=0..1".into(),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn point(self, t: f64) -> Point {
        match self {
            Self::Line(_, b) if t >= 1. => b,
            Self::Line(a, b) => a.lerp(b, t),
            Self::Quad(q) => q.eval(t),
            Self::Cubic(c) => c.eval(t),
            Self::Arc(s) => {
                let (sin, cos) = angle(s, t).sin_cos();
                Point::from(s.center()) + Vec2::new(cos, sin) * s.radius()
            }
        }
    }

    // Only a repeated cubic endpoint needs a removable factor here.
    // Collinear stops have already been reduced to source lines.
    fn endpoint_field(self, t: I) -> Option<(Factor, [Jet; 2])> {
        let Self::Cubic(c) = self else { return None };
        let (factor, [a, b]) = endpoint_velocity(c, |p, q, k| {
            let delta = |p, q| exact(q).add(exact(p).neg()).mul(exact(k));
            [delta(p.x, q.x), delta(p.y, q.y)]
        })?;
        let velocity = std::array::from_fn(|i| {
            let slope = b[i].add(a[i].neg());
            Jet([a[i].add(t.mul(slope)), slope, I::ZERO, I::ZERO, I::ZERO])
        });
        Some((factor, velocity))
    }

    pub(super) fn curvature_bounds(self, t: I, d: f64) -> Option<[I; 4]> {
        match self.endpoint_field(t) {
            Some((factor, v)) => curvature_bounds(v, factor.jet(t), d),
            None => curvature_bounds(self.jets(t).map(|(_, v)| v), Jet::constant(1.), d),
        }
    }

    // (coordinate, derivative), through fourth order. In particular a cubic
    // control outside a log domain does not imply an invalid source point.
    fn jets(self, t: I) -> [(Jet, Jet); 2] {
        let component = |p: Point, i: usize| [p.x, p.y][i];
        match self {
            Self::Line(a, b) => std::array::from_fn(|i| {
                let x = exact(component(a, i));
                let y = exact(component(b, i));
                let v = y.add(x.neg());
                // Bound the image by its two ends. In particular the small
                // end of a descending log interval is y, not x + (y - x).
                let at = |u: f64| {
                    if u >= 1. {
                        y
                    } else {
                        x.mul(I::ONE.add(exact(-u))).add(y.mul(exact(u)))
                    }
                };
                let lo = at(t.low);
                let hi = at(t.high);
                let range = I {
                    low: lo.low.min(hi.low),
                    high: lo.high.max(hi.high),
                };
                (
                    Jet([range, v, I::ZERO, I::ZERO, I::ZERO]),
                    Jet([v, I::ZERO, I::ZERO, I::ZERO, I::ZERO]),
                )
            }),
            Self::Quad(q) => std::array::from_fn(|i| {
                let [a, b, c] = [q.p0, q.p1, q.p2].map(|p| exact(component(p, i)));
                let u = b.add(a.neg());
                let d2 = c.add(b.neg()).add(u.neg());
                let x = a.add(u.mul(exact(2.)).add(d2.mul(t)).mul(t));
                let dx = u.add(d2.mul(t)).mul(exact(2.));
                (
                    Jet([x, dx, d2, I::ZERO, I::ZERO]),
                    Jet([dx, d2.mul(exact(2.)), I::ZERO, I::ZERO, I::ZERO]),
                )
            }),
            Self::Cubic(c) => std::array::from_fn(|i| {
                let [a, b, c, d] = [c.p0, c.p1, c.p2, c.p3].map(|p| exact(component(p, i)));
                let diff = |x: I, y: I| y.add(x.neg());
                let lerp = |x: I, y: I| x.add(diff(x, y).mul(t));
                let (u, v, w) = (diff(a, b), diff(b, c), diff(c, d));
                let x = lerp(lerp(lerp(a, b), lerp(b, c)), lerp(lerp(b, c), lerp(c, d)));
                let dx = lerp(lerp(u, v), lerp(v, w)).mul(exact(3.));
                let d2 = lerp(diff(u, v), diff(v, w)).mul(exact(3.));
                let d3 = diff(diff(u, v), diff(v, w));
                (
                    Jet([x, dx, d2, d3, I::ZERO]),
                    Jet([dx, d2.mul(exact(2.)), d3.mul(exact(3.)), I::ZERO, I::ZERO]),
                )
            }),
            Self::Arc(s) => {
                let w = s.sweep_radians();
                let [cos, sin] = arc_bounds(s, t);
                let x = cos.mul(exact(s.radius()));
                let y = sin.mul(exact(s.radius()));
                std::array::from_fn(|i| {
                    let (p, v) = if i == 0 { (x, y.neg()) } else { (y, x) };
                    let trig = [p, v, p.neg(), v.neg(), p, v];
                    let mut z = [I::ZERO; 5];
                    let mut dz = [I::ZERO; 5];
                    let mut factor = I::ONE;
                    for k in 0..5 {
                        z[k] = trig[k].mul(factor);
                        dz[k] = trig[k + 1].mul(factor).mul(exact(w));
                        factor = factor
                            .mul(exact(w))
                            .div_positive(exact([1., 2., 3., 4., 5.][k]));
                    }
                    z[0] = z[0].add(exact(component(s.center().into(), i)));
                    (Jet(z), Jet(dz))
                })
            }
        }
    }
}

// The fourth velocity coefficient supplies the third derivative of
// the turning rate, including on a nonlinear scale branch.
fn curvature_bounds([x, y]: [Jet; 2], factor: Jet, d: f64) -> Option<[I; 4]> {
    let squared = x.mul(x).add(y.mul(y));
    let cross = x.mul(y.derivative()).add(y.mul(x.derivative()).scale(-1.));
    let rate = cross.divide(squared)?;
    let speed = squared.sqrt()?.mul(factor).add(rate.scale(d));
    let mut k = rate.divide(speed)?;
    let mut bounds = [k.0[0]; 4];
    for value in &mut bounds[1..] {
        k = k.derivative().divide(speed)?;
        *value = k.0[0];
    }
    Some(bounds)
}

fn angle(s: ArcSegment, t: f64) -> f64 {
    s.start_radians() + (s.sweep_radians() * t) % std::f64::consts::TAU
}

// Bound sin and cos independently of the accuracy of a libm sample.
// Reduce the midpoint by whole turns, keeping 2π in an outward interval.
// On |r| <= 3.15, the next terms after degree 32/33 are below 1e-20.
// Extend to the whole interval by the 1-Lipschitz property.
fn arc_bounds(s: ArcSegment, t: I) -> [I; 2] {
    let w = s.sweep_radians();
    let mid = t.low.midpoint(t.high);
    let base = exact(s.start_radians()).add(exact(w).mul(exact(mid)));
    trig_bounds(base, (w.abs() * (t.high - mid).max(mid - t.low)).next_up())
}

fn trig_bounds(base: I, radius: f64) -> [I; 2] {
    use std::f64::consts::TAU;
    let turns = (base.low / TAU).round();
    let r = base.add(
        I {
            low: TAU.next_down(),
            high: TAU.next_up(),
        }
        .mul(exact(-turns)),
    );
    let square = r.mul(r).neg();
    let pad = (radius + 1e-20).next_up();
    let series = |odd: i32| {
        let mut sum = I::ONE;
        for k in (1..=16).rev() {
            let n = 2 * k + odd;
            sum = I::ONE.add(sum.mul(square).div_positive(exact(f64::from(n * (n - 1)))));
        }
        let center = if odd == 1 { r.mul(sum) } else { sum };
        center.add(I {
            low: -pad,
            high: pad,
        })
    };
    [series(0), series(1)]
}

// Bound atan2 roundoff by comparing the resulting direction with the
// supplied unit vector. Angular error <= π/2 times chord length. The
// normalized integer ratios have one rounding plus 64 guard bits.
pub(super) fn phase(x: f64, y: f64) -> (f64, f64) {
    let angle = y.atan2(x);
    let [c, s] = trig_bounds(exact(angle), 0.);
    let dx = magnitude(c.add(exact(-x)));
    let dy = magnitude(s.add(exact(-y)));
    (angle, 2. * (dx + dy + 2. * f64::EPSILON))
}

fn linear(m: Affine2D, [x, y]: [Jet; 2]) -> [Jet; 2] {
    let [a, b, c, d, _, _] = m.coeffs();
    [x.scale(a).add(y.scale(c)), x.scale(b).add(y.scale(d))]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Branch {
    Negative,
    Central,
    Positive,
}

#[derive(Clone, Copy)]
pub(super) struct Cell {
    pub branches: [Branch; 2],
    // A restricted subcurve has a new unit parameter, but only its
    // original fraction of the retained piece's quadrature tolerance.
    pub share: f64,
    // Original command bounds before restricting a smooth SymLog cell.
    pub span: Option<[f64; 2]>,
}

impl Cell {
    pub(super) const WHOLE: Self = Self {
        branches: [Branch::Central; 2],
        share: 1.,
        span: None,
    };
}

pub(super) struct Trace {
    pub(super) cell: Cell,
    pub(super) source: Source,
    pub(super) map: Rc<CurveMap>,
    pub(super) command: usize,
}

// P' = h V. The direction field V and its norm are regular even at
// a simple endpoint stop. Restore h for all derivatives of P and |P'|.
struct Motion {
    v: [Jet; 2],
    norm: Jet,
    factor: Option<Factor>,
    t: I,
}

#[derive(Clone, Copy)]
struct Velocity {
    direction: Vec2,
    speed: f64,
}

impl Factor {
    fn jet(self, t: I) -> Jet {
        let u = Jet([t, I::ONE, I::ZERO, I::ZERO, I::ZERO]);
        match self {
            Self::T => u,
            Self::OneMinusT => Jet::constant(1.).add(u.scale(-1.)),
        }
    }
}

fn magnitude(i: I) -> f64 {
    i.low.abs().max(i.high.abs())
}

impl Motion {
    fn restore(&self, v: Jet) -> Jet {
        self.factor.map_or(v, |h| h.jet(self.t).mul(v))
    }

    // Simpson remainder <= h^5 max |speed''''| / 2880. Test the
    // error per unit parameter, so accepted errors sum over [0,1].
    fn integrable(&self, h: f64, share: f64) -> bool {
        magnitude(self.restore(self.norm).0[4]) * h.powi(4) / 120. <= ACCURACY / 4. * share
    }

    fn regular(&self, d: f64) -> bool {
        let [x, y] = self.v.map(|v| v.0);
        let cross = x[0].mul(y[1]).add(y[0].mul(x[1]).neg());
        // A zero of h alone does not change direction on P. A
        // nonzero parallel must have positive speed even there.
        if d == 0. {
            return true;
        }
        let norm = self.norm.0[0];
        let cube = norm.mul(norm).mul(norm);
        let base = self.factor.map_or(cube, |h| h.jet(self.t).0[0].mul(cube));
        base.add(cross.mul(exact(d))).low > 0.
    }

    // Cubic Hermite error <= h^4 max |Q''''| / 384, componentwise.
    fn edge_error(&self, h: f64, d: f64) -> Option<f64> {
        let [x, y] = self.v;
        let fourth = |v: Jet, n: Jet| -> Option<f64> {
            let q = self.restore(v).0[3]
                .div_positive(exact(4.))
                .add(n.divide(self.norm)?.0[4].mul(exact(d)));
            Some(magnitude(q))
        };
        Some(h.powi(4) * fourth(x, y)?.hypot(fourth(y, x.scale(-1.))?) / 16.)
    }
}

fn interval_error(t: I, why: &str) -> Error {
    Error::Render(format!("t={}..{}: {why}", t.low, t.high).into())
}

fn halves(t: I) -> [I; 2] {
    let mid = t.low.midpoint(t.high);
    [
        I {
            low: t.low,
            high: mid,
        },
        I {
            low: mid,
            high: t.high,
        },
    ]
}

// At this width on the unit domain, another split would need quarter
// points closer than the binary64 spacing immediately below 1. Use the
// same resolution at both ends, independent of the traversal direction.
pub(super) const MIN_WIDTH: f64 = f64::EPSILON;

impl Trace {
    pub(super) fn new(source: Source, map: &Rc<CurveMap>, command: usize, cell: Cell) -> Self {
        Self {
            source,
            map: Rc::clone(map),
            command,
            cell,
        }
    }

    pub(super) fn positions(&self, t: I) -> Result<[I; 2]> {
        self.page_box(self.inputs(t).map(|(p, _)| p.0[0]), true)
    }

    // Unlike offset regularity, monotonicity of a CSS component needs
    // only its own derivative. Intersect the direct image with the
    // mean-value enclosure to retain cancellation near a turning point.
    pub(super) fn bounds(&self, t: I, mid: f64) -> Result<([I; 2], Option<[I; 2]>)> {
        let inputs = self.inputs(t);
        let mut page = self.page_box(inputs.map(|(p, _)| p.0[0]), true)?;
        let velocity = self.page_velocity(&inputs).map(|v| v.map(|j| j.0[0]));
        if let Some(v) = velocity {
            let center = self.positions(exact(mid))?;
            for i in 0..2 {
                let range = center[i].add(v[i].mul(t.add(exact(-mid))));
                page[i].low = page[i].low.max(range.low);
                page[i].high = page[i].high.min(range.high);
                if page[i].low > page[i].high {
                    return Err(self.error(t, "inconsistent viewport projection bounds"));
                }
            }
        }
        Ok((page, velocity))
    }

    fn inputs(&self, t: I) -> [(Jet, Jet); 2] {
        let jets = self.source.jets(t);
        let mut p = linear(self.map.before, jets.map(|(x, _)| x));
        let v = linear(self.map.before, jets.map(|(_, v)| v));
        let [_, _, _, _, tx, ty] = self.map.before.coeffs();
        // Near an extremum, interval evaluation of the control polynomial
        // loses the cancellation in P'. Use the mean value enclosure.
        if t.low < t.high && matches!(self.source, Source::Quad(_) | Source::Cubic(_)) {
            let mid = t.low.midpoint(t.high);
            let center = linear(
                self.map.before,
                self.source.jets(exact(mid)).map(|(x, _)| x),
            );
            for i in 0..2 {
                p[i].0[0] = center[i].0[0].add(v[i].0[0].mul(t.add(exact(-mid))));
            }
        }
        std::array::from_fn(|i| {
            let x = p[i].add(Jet::constant([tx, ty][i]));
            let Some((scale, offset)) = self.map.conversion(i) else {
                return (x, v[i]);
            };
            let x = x.add(Jet::constant(-offset));
            let divide = |jet: Jet| Jet(jet.0.map(|value| quotient(value, scale)));
            (divide(x), divide(v[i]))
        })
    }

    // Keep the denominator jet until its sign is certified on this
    // interval. q = c/u, q' = -q * u'/u through fourth order.
    fn primary(&self, i: usize, (u, v): (Jet, Jet)) -> Option<(Jet, Jet)> {
        let Some(c) = self.map.reciprocal(i) else {
            return Some((u, v));
        };
        let sign = if self.map.negative[i] { -1. } else { 1. };
        let denominator = u.scale(sign);
        let q = Jet::constant(c * sign).divide(denominator)?;
        let derivative = q.mul(v.scale(-sign).divide(denominator)?);
        Some((q, derivative))
    }

    // Establish the domain before spending the length budget approaching
    // a singularity from its valid side.
    fn domain(&self, t: I) -> Result<()> {
        crate::operation::checkpoint()?;
        for (i, input) in self.inputs(t).into_iter().enumerate() {
            let scale = &self.map.scales[i];
            // SymLog has a real domain on both sides of either threshold.
            // Its one-sided derivative is chosen by the source partition.
            let valid = |input| {
                self.primary(i, input).is_some_and(|(x, v)| {
                    matches!(scale, AxisScale::SymLog { .. })
                        || x.scaled_velocity(v, scale, self.cell.branches[i]).is_some()
                })
            };
            if !valid(input) {
                // An unresolved point is already necessary for both
                // children. Subdividing either child cannot remove it.
                let mid = exact(t.low.midpoint(t.high));
                let unresolved = !valid(self.inputs(mid)[i]);
                if t.high - t.low <= MIN_WIDTH || unresolved {
                    return Err(interval_error(
                        if unresolved { mid } else { t },
                        &format!(
                            "cannot bound {} {} domain or smooth branch",
                            ["x", "y"][i],
                            scale.kind_name()
                        ),
                    ));
                }
                for half in halves(t) {
                    self.domain(half)?;
                }
                break;
            }
        }
        Ok(())
    }

    fn page_velocity(&self, inputs: &[(Jet, Jet); 2]) -> Option<[Jet; 2]> {
        let scale = |i: usize| {
            let (x, v) = self.primary(i, inputs[i])?;
            x.scaled_velocity(v, &self.map.scales[i], self.cell.branches[i])
        };
        Some(linear(self.map.after, [scale(0)?, scale(1)?]))
    }

    // Coordinate jets, including the mean-value enclosure in inputs(),
    // always describe the true curve. Only the velocity operand of the
    // projection Jacobian may have a common scalar removed.
    fn direction_field(&self, t: I) -> Option<([Jet; 2], Option<Factor>)> {
        let mut inputs = self.inputs(t);
        let factor = self.source.endpoint_field(t).map(|(factor, v)| {
            let v = linear(self.map.before, v);
            for (i, (_, velocity)) in inputs.iter_mut().enumerate() {
                *velocity = match self.map.conversion(i) {
                    Some((scale, _)) => Jet(v[i].0.map(|x| quotient(x, scale))),
                    None => v[i],
                };
            }
            factor
        });
        Some((self.page_velocity(&inputs)?, factor))
    }

    fn motion(&self, t: I) -> Option<Motion> {
        let ([x, y], factor) = self.direction_field(t)?;
        let norm = x.mul(x).add(y.mul(y)).sqrt()?;
        if !norm
            .0
            .iter()
            .all(|i| i.low.is_finite() && i.high.is_finite())
        {
            return None;
        }
        Some(Motion {
            v: [x, y],
            norm,
            factor,
            t,
        })
    }

    fn error(&self, t: I, why: &str) -> Error {
        Error::Render(format!("command {} at t={}..{}: {why}", self.command, t.low, t.high).into())
    }

    pub(super) fn point(&self, t: f64) -> Result<Point> {
        self.checked_point(t)
            .map_err(|e| e.with_prefix(&format!("command {} at t={t}", self.command)))
    }

    /// A trace has already been restricted to one side of every break.
    /// Both consumers use this same command, cell and branch transform.
    pub(super) fn measure(&self, part: &mut Part) -> Result<()> {
        super::push_source(
            part,
            self.source,
            &self.map,
            self.command,
            self.cell,
            &|p| self.map.point(p.into()).map(Point::from),
        )
    }

    /// Emit the native paint commands with their upper parameters on
    /// this trace. Quadrature panels need not coincide with ink knots.
    /// Return whether this traversal needs the original curved dash
    /// operand, even when every emitted command is a LineTo.
    pub(super) fn paint(
        &self,
        mut emit: impl FnMut(f64, PathCommand) -> Result<()>,
    ) -> Result<bool> {
        match self.source {
            Source::Quad(q) if self.map.affine() => {
                let (a, b) = self.map.point(q.p1.into())?;
                let (x, y) = self.map.point(q.p2.into())?;
                emit(1., PathCommand::QuadTo(a, b, x, y))?;
            }
            Source::Cubic(c) if self.map.affine() => {
                let (a, b) = self.map.point(c.p1.into())?;
                let (u, v) = self.map.point(c.p2.into())?;
                let (x, y) = self.map.point(c.p3.into())?;
                emit(1., PathCommand::CubicTo(a, b, u, v, x, y))?;
            }
            Source::Line(a, b) if self.map.affine() || axial(a, b, self.map.before)? => {
                let p = self.point(1.)?;
                emit(1., PathCommand::LineTo(p.x, p.y))?;
                return Ok(false);
            }
            _ => {
                self.source.check_angle()?;
                self.chords(I { low: 0., high: 1. }, &mut |t, p| {
                    emit(t, PathCommand::LineTo(p.x, p.y))
                })?;
            }
        }
        Ok(true)
    }

    /// Linear interpolation on [a,b] has component error at most
    /// (b-a)^2 sup |P''| / 8. The first Taylor coefficient of page
    /// velocity encloses that acceleration even at a stationary point.
    fn chords(&self, t: I, emit: &mut impl FnMut(f64, Point) -> Result<()>) -> Result<()> {
        crate::operation::checkpoint()?;
        let h = t.high - t.low;
        if let Some([vx, vy]) = self.page_velocity(&self.inputs(t)) {
            let acceleration = magnitude(vx.0[1]).hypot(magnitude(vy.0[1]));
            // Reserve room within 0.15 CSS px for endpoint and SVG rounding.
            if h * h * acceleration <= 8. * 0.14 {
                return emit(t.high, self.point(t.high)?);
            }
        }
        if h <= MIN_WIDTH {
            return Err(self.error(t, "cannot bound native path chord error"));
        }
        for half in halves(t) {
            self.chords(half, emit)?;
        }
        Ok(())
    }

    // Dash origins require travel through hidden parts, but not a
    // tangent there. Near a stationary point, bound the contribution
    // by the velocity box instead of demanding a unit tangent.
    pub(super) fn travel(&self, end: f64) -> Result<f64> {
        self.integrate(I { low: 0., high: end })
    }

    fn integrate(&self, t: I) -> Result<f64> {
        crate::operation::check()?;
        let h = t.high - t.low;
        if self
            .motion(t)
            .is_some_and(|m| m.integrable(h, self.cell.share))
        {
            let speed = |u| {
                self.motion(exact(u))
                    .map(|m| m.restore(m.norm).0[0])
                    .filter(|v| v.high - v.low <= ACCURACY * self.cell.share / 4.)
                    .map(|v| v.low.midpoint(v.high))
            };
            let (Some(a), Some(b), Some(c)) =
                (speed(t.low), speed(t.low.midpoint(t.high)), speed(t.high))
            else {
                return Err(self.error(t, "native dash speed loses CSS precision"));
            };
            return Ok(h * (a + 4. * b + c) / 6.);
        }
        if let Some([x, y]) = self.page_velocity(&self.inputs(t)) {
            let bound = magnitude(x.0[0]).hypot(magnitude(y.0[0]));
            if bound <= ACCURACY * self.cell.share / 4. {
                return Ok(h * bound / 2.);
            }
        }
        if h <= MIN_WIDTH {
            return Err(self.error(t, "cannot certify native dash travel"));
        }
        let [a, b] = halves(t);
        Ok(self.integrate(a)? + self.integrate(b)?)
    }

    // The analytic truncation bound cannot recover digits lost to e.g.
    // a huge origin and a tiny log window. Check station and Hermite
    // endpoint evaluation against the monotone image of the input box.
    fn checked_point(&self, t: f64) -> Result<Point> {
        let p = Point::from(self.map.point(self.source.point(t).into())?);
        self.check_position(self.inputs(exact(t)).map(|(x, _)| x.0[0]), p)?;
        Ok(p)
    }

    fn page_box(&self, inputs: [I; 2], open: bool) -> Result<[I; 2]> {
        let scaled = |i: usize| -> Result<I> {
            let mut x = inputs[i];
            if let Some(c) = self.map.reciprocal(i) {
                // Topology proves the open arm even if a denominator
                // enclosure at its end contains zero. Only clipping can
                // use the infinite limit; a station must be finite.
                let (u, n) = if self.map.negative[i] {
                    (x.neg(), -c)
                } else {
                    (x, c)
                };
                if !open && u.low <= 0. {
                    return Err(Error::Render(
                        "cannot bound reciprocal denominator away from zero".into(),
                    ));
                }
                let magnitude = I {
                    low: if u.high > 0. {
                        (n.abs() / u.high).next_down()
                    } else {
                        f64::MAX
                    },
                    high: if u.low <= 0. {
                        f64::INFINITY
                    } else {
                        (n.abs() / u.low).next_up()
                    },
                };
                x = if n < 0. { magnitude.neg() } else { magnitude };
            }
            let axis = &self.map.scales[i];
            // The source partition already proved the open domain.
            // Infinite one-sided limits can exclude a whole pole tail
            // from a finite rectangle without choosing an epsilon.
            let lo = if open
                && (x.low == f64::NEG_INFINITY
                    || x.low <= 0.
                        && matches!(
                            axis,
                            AxisScale::Log10 | AxisScale::Log { .. } | AxisScale::Logit
                        ))
            {
                f64::NEG_INFINITY
            } else {
                axis.forward(x.low)?
            };
            let hi = if open
                && (x.high == f64::INFINITY || x.high >= 1. && matches!(axis, AxisScale::Logit))
            {
                f64::INFINITY
            } else {
                axis.forward(x.high)?
            };
            Ok(I {
                low: lo.min(hi).next_down(),
                high: hi.max(lo).next_up(),
            }
            .add(exact(-self.map.origins[i])))
        };
        let (x, y) = (scaled(0)?, scaled(1)?);
        let [xx, yx, xy, yy, tx, ty] = self.map.after.coeffs();
        let row = |u, v, shift| x.mul(exact(u)).add(y.mul(exact(v))).add(exact(shift));
        Ok([row(xx, xy, tx), row(yx, yy, ty)])
    }

    fn check_position(&self, inputs: [I; 2], p: Point) -> Result<()> {
        let [x, y] = self.page_box(inputs, false)?;
        let error = magnitude(x.add(exact(-p.x))).hypot(magnitude(y.add(exact(-p.y))));
        if !error.is_finite() || error > ACCURACY {
            return Err(Error::Render(
                "cannot bound projected position at CSS precision".into(),
            ));
        }
        Ok(())
    }

    fn derivatives(&self, t: f64, offset: f64) -> Result<(Velocity, Vec2)> {
        let m = self
            .motion(exact(t))
            .ok_or_else(|| interval_error(exact(t), "cannot bound tangent"))?;
        if !m.regular(offset) {
            return Err(interval_error(
                exact(t),
                "cannot establish regular projected offset",
            ));
        }
        // Do not refine a long tail towards an endpoint whose required
        // quadrature width already falls below parameter resolution.
        if !m.integrable(MIN_WIDTH, self.cell.share) {
            return Err(interval_error(
                exact(t),
                "arc length bound requires finer parameter resolution",
            ));
        }
        let vector = |k: usize| {
            let [x, y] = m.v.map(|j| j.0[k].low.midpoint(j.0[k].high));
            Vec2::new(x, y)
        };
        let velocity = vector(0);
        let [dx, dy] = m.v.map(|j| j.0[0].high - j.0[0].low);
        if dx.hypot(dy) > velocity.hypot() * 1e-10 {
            return Err(interval_error(
                exact(t),
                "projected velocity loses precision",
            ));
        }
        let h = m.factor.map_or(1., |f| f.value(t));
        Ok((
            Velocity {
                direction: velocity,
                speed: h * velocity.hypot(),
            },
            vector(1),
        ))
    }

    pub(super) fn locate(&self, error: Error) -> Error {
        error.with_prefix(&format!("command {}", self.command))
    }

    pub(super) fn tangent(&self, t: f64) -> Result<Vec2> {
        self.velocity(t).map(|v| v.direction.normalize())
    }

    fn velocity(&self, t: f64) -> Result<Velocity> {
        self.derivatives(t, 0.)
            .map(|(v, _)| v)
            .map_err(|e| self.locate(e))
    }

    fn push_interval(self: &Rc<Self>, part: &mut Part, t: I) -> Result<()> {
        let first = self.derivatives(t.low, part.offset)?.0;
        let last = self.derivatives(t.high, part.offset)?.0;
        self.split(part, t, first, last)
    }

    fn split(
        self: &Rc<Self>,
        part: &mut Part,
        t: I,
        first: Velocity,
        last: Velocity,
    ) -> Result<()> {
        crate::operation::check()?;
        let h = t.high - t.low;
        let motion = self.motion(t);
        let why = match motion {
            None => "cannot bound scale domain, branch or nonzero velocity",
            Some(m) if !m.regular(part.offset) => "cannot establish regular projected offset",
            Some(m) if !m.integrable(h, self.cell.share) => "arc length error bound exceeded",
            Some(_) => {
                if part.edges.len().is_multiple_of(64) {
                    crate::operation::checkpoint()?;
                }
                let span = Span {
                    trace: Rc::clone(self),
                    t,
                    first,
                    last,
                };
                return part
                    .push(Curve::Projected(span))
                    .map_err(|e| e.with_prefix(&format!("t={}..{}", t.low, t.high)));
            }
        };
        if h <= MIN_WIDTH {
            return Err(interval_error(t, why));
        }
        // Check each mandatory endpoint before refining towards it. A
        // singular offset or indeterminate velocity cannot converge there.
        let [left, right] = halves(t);
        let middle = self.derivatives(left.high, part.offset)?.0;
        self.split(part, left, first, middle)?;
        self.split(part, right, middle, last)
    }
}

// Divide directly rather than forming a possibly overflowing reciprocal.
fn quotient(value: I, scale: f64) -> I {
    let value = if scale < 0. { value.neg() } else { value };
    I {
        low: (value.low / scale.abs()).next_down(),
        high: (value.high / scale.abs()).next_up(),
    }
}

// A parameter enclosure is not a CSS bound, especially near a log pole.
// Compare the projected subcurve endpoint to the entire isolating box.
pub(super) fn check_cut(
    source: Source,
    map: &Rc<CurveMap>,
    command: usize,
    t: f64,
    radius: f64,
    endpoint: Point,
) -> Result<()> {
    let trace = Trace::new(source, map, command, Cell::WHOLE);
    let inputs = if matches!(source, Source::Line(..)) && radius == 0. {
        // Each line coordinate was rounded once from the exact crossing,
        // independently of the parameter used to order the events.
        let [x, y] = [endpoint.x, endpoint.y].map(|v| I {
            low: v.next_down(),
            high: v.next_up(),
        });
        let [a, b, c, d, e, f] = map.before.coeffs();
        let row = |u, v, w| x.mul(exact(u)).add(y.mul(exact(v))).add(exact(w));
        let raw = [row(a, c, e), row(b, d, f)];
        std::array::from_fn(|i| match map.conversion(i) {
            Some((scale, offset)) => quotient(raw[i].add(exact(-offset)), scale),
            None => raw[i],
        })
    } else {
        let interval = I {
            low: (t - radius).next_down().max(0.),
            high: (t + radius).next_up().min(1.),
        };
        trace.inputs(interval).map(|(x, _)| x.0[0])
    };
    let p = map.point(endpoint.into())?;
    trace.check_position(inputs, p.into())
}

// Test the original controls: rounding a subsegment can change the
// collinearity or turn a repeated velocity root into two simple roots.
pub(super) fn traverse_lines(
    source: Source,
    range: std::ops::Range<f64>,
    mut visit: impl FnMut(Source) -> Result<()>,
) -> Result<bool> {
    if let Some(turns) = line::turns(source)? {
        let mut start = source.point(range.start);
        for t in turns
            .into_iter()
            .filter(|t| *t > range.start && *t < range.end)
            .chain([range.end])
        {
            let end = source.point(t);
            if end == start {
                return Err(Error::Render(
                    format!("unresolvable source reversal at t={t}").into(),
                ));
            }
            // These are source lines, still subject to the full nonlinear map.
            visit(Source::Line(start, end))?;
            start = end;
        }
        return Ok(true);
    }
    Ok(false)
}

pub(super) fn push(
    part: &mut Part,
    source: Source,
    map: &Rc<CurveMap>,
    command: usize,
    cell: Cell,
) -> Result<()> {
    source.check_angle()?;
    let trace = Rc::new(Trace::new(source, map, command, cell));
    let full = I { low: 0., high: 1. };
    if !map.affine() {
        trace.domain(full)?;
    }
    if let Source::Line(a, b) = source {
        if axial(a, b, map.before)? {
            // Even across SymLog thresholds the image is monotone and
            // straight, so no velocity integration or derivative is needed.
            let endpoint = |u| {
                trace
                    .checked_point(u)
                    .map_err(|e| e.with_prefix(&format!("t={u}")))
            };
            let start = endpoint(0.)?;
            let end = endpoint(1.)?;
            if start == end {
                return Err(interval_error(full, "unresolvable projected line"));
            }
            return part.push(Curve::Line(start, end, super::LineSource::Projected));
        }
    }
    trace.push_interval(part, full)
}

#[derive(Clone)]
pub(super) struct Span {
    trace: Rc<Trace>,
    t: I,
    first: Velocity,
    last: Velocity,
}

impl Span {
    pub(super) fn same_trace(&self, next: &Self) -> bool {
        Rc::ptr_eq(&self.trace, &next.trace) && self.t.high.to_bits() == next.t.low.to_bits()
    }

    pub(super) fn curvature_bounds(&self, t: I, d: f64) -> Option<[I; 4]> {
        let (v, factor) = self.trace.direction_field(t)?;
        curvature_bounds(v, factor.map_or(Jet::constant(1.), |f| f.jet(t)), d)
    }

    // Invert only within the already measured Simpson panel. Work in
    // trace parameters, reusing the endpoint velocity for both the
    // turning correction and Newton step, then for the actual normal.
    pub(super) fn bend_frame(&self, s: f64, length: f64, d: f64) -> Result<(f64, Vec2, f64)> {
        let (mut lo, mut hi) = (self.t.low, self.t.high);
        let mut t = self.parameter((s / length).clamp(0., 1.));
        loop {
            crate::operation::check()?;
            let (v, a) = self
                .trace
                .derivatives(t, d)
                .map_err(|e| self.trace.locate(e))?;
            let rate = v.direction.cross(a) / v.direction.hypot2();
            let speed = v.speed + d * rate;
            if !speed.is_finite() || speed <= 0. {
                return Err(self
                    .trace
                    .error(exact(t), "cannot resolve projected offset speed"));
            }
            let residual = if s <= 0. || s >= length {
                0.
            } else {
                self.partial_length(t, v, d)? - s
            };
            // Near a steep log end the nearest representable parameter
            // can miss the tighter Newton target. Keep the CSS error cap.
            let resolution = 0.5 * speed * (t.next_up() - t);
            if residual.abs() <= resolution.clamp(ACCURACY / 1024., ACCURACY / 2.) {
                return Ok((t, v.direction.normalize(), rate / speed));
            }
            if residual < 0. {
                lo = t;
            } else {
                hi = t;
            }
            let next = t - residual / speed;
            t = if lo < next && next < hi {
                next
            } else {
                lo.midpoint(hi)
            };
            if !(lo < t && t < hi) {
                return Err(self.inverse_error());
            }
        }
    }

    pub(super) fn point(&self, t: f64) -> Result<Point> {
        self.trace.point(t)
    }

    pub(super) fn forward(&self, a: f64, b: f64, axis: Vec2) -> Result<bool> {
        self.forward_interval(
            I {
                low: self.parameter(a),
                high: self.parameter(b),
            },
            axis,
            &mut 256,
        )
    }

    fn forward_interval(&self, t: I, axis: Vec2, budget: &mut usize) -> Result<bool> {
        crate::operation::check()?;
        let ([x, y], _) = self.trace.direction_field(t).ok_or_else(|| {
            self.trace
                .error(t, "cannot establish projected port direction")
        })?;
        let projection = x.0[0].mul(exact(axis.x)).add(y.0[0].mul(exact(axis.y)));
        if projection.low > 0. {
            return Ok(true);
        }
        if projection.high <= 0. {
            return Ok(false);
        }
        // A turn anywhere ends this visit. Check both ends before
        // refining towards a transverse tangent in the interior.
        for u in [t.low, t.low.midpoint(t.high), t.high] {
            if self.trace.velocity(u)?.direction.dot(axis) <= 0. {
                return Ok(false);
            }
        }
        if t.high - t.low <= MIN_WIDTH || *budget == 0 {
            return Err(self.trace.error(t, "cannot establish projected port visit"));
        }
        let [a, b] = halves(t);
        *budget -= 1;
        Ok(self.forward_interval(a, axis, budget)? && self.forward_interval(b, axis, budget)?)
    }

    pub(super) fn domain(&self) -> std::ops::Range<f64> {
        self.t.low..self.t.high
    }

    pub(super) fn refine(&self, part: &mut Part) -> Result<()> {
        self.trace
            .push_interval(part, self.t)
            .map_err(|e| self.trace.locate(e))
    }

    pub(super) fn inverse_error(&self) -> Error {
        self.trace
            .error(self.t, "projected inverse arc length did not converge")
    }

    fn parameter(&self, u: f64) -> f64 {
        self.t.low + u * (self.t.high - self.t.low)
    }

    pub(super) fn sample(&self, u: f64) -> Result<(Point, Vec2)> {
        let t = self.parameter(u);
        Ok((self.trace.point(t)?, self.trace.tangent(t)?))
    }

    pub(super) fn ends(&self) -> (Vec2, Vec2) {
        (
            self.first.direction.normalize(),
            self.last.direction.normalize(),
        )
    }

    pub(super) fn length_error(&self) -> f64 {
        // Accepted panels share the source interval's quadrature budget.
        ACCURACY / 4. * (self.t.high - self.t.low) * self.trace.cell.share
    }

    pub(super) fn length(&self, u: f64, d: f64) -> Result<f64> {
        let t = self.parameter(u);
        let b = if u >= 1. {
            self.last
        } else {
            self.trace.velocity(t)?
        };
        self.partial_length(t, b, d)
    }

    fn partial_length(&self, t: f64, b: Velocity, d: f64) -> Result<f64> {
        let a = self.first;
        let mid = self.trace.velocity(self.t.low.midpoint(t))?;
        let length = (t - self.t.low) * (a.speed + 4. * mid.speed + b.speed) / 6.;
        // The velocity box excludes zero, hence all velocities lie in an
        // open half-plane. No branch cut in this panel's tangent change.
        let angle = a
            .direction
            .cross(b.direction)
            .atan2(a.direction.dot(b.direction));
        if (length + d.abs()) * f64::EPSILON > ACCURACY / 32. {
            return Err(self.trace.error(self.t, "offset length loses precision"));
        }
        Ok(length + d * angle)
    }

    pub(super) fn append(
        &self,
        a: f64,
        b: f64,
        d: f64,
        path: &mut BezPath,
        tolerance: f64,
    ) -> Result<()> {
        self.edge(
            I {
                low: self.parameter(a),
                high: self.parameter(b),
            },
            d,
            path,
            tolerance,
            0,
        )
    }

    fn edge(&self, t: I, d: f64, path: &mut BezPath, tolerance: f64, depth: u8) -> Result<()> {
        crate::operation::check()?;
        let h = t.high - t.low;
        if self
            .trace
            .motion(t)
            .is_some_and(|m| m.regular(d) && m.edge_error(h, d).is_some_and(|e| e <= tolerance))
        {
            let end = |u| -> Result<(Point, Vec2)> {
                let (v, a) = self
                    .trace
                    .derivatives(u, d)
                    .map_err(|e| self.trace.locate(e))?;
                let tangent = v.direction.normalize();
                let q = self.trace.point(u)? + left(tangent) * d;
                let speed = v.speed + d * v.direction.cross(a) / v.direction.hypot2();
                Ok((q, tangent * (speed * h / 3.)))
            };
            let (p, v) = end(t.low)?;
            let (q, w) = end(t.high)?;
            path.curve_to(p + v, q - w, q);
            return Ok(());
        }
        if depth >= 24 {
            return Err(self
                .trace
                .error(t, "cannot bound decoration curvature or edge error"));
        }
        for half in halves(t) {
            self.edge(half, d, path, tolerance, depth + 1)?;
        }
        Ok(())
    }
}
