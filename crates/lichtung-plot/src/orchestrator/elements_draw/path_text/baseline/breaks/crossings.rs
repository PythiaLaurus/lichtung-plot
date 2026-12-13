//! Crossings of a raw open break boundary after source affines. Only odd
//! roots change membership. The sign immediately after t=0 plus the ordered
//! crossings determines every open cell, including tangencies from inside.

mod common;

use super::{push, Source};
use crate::numeric::binary::{signed_ratio, units};
use crate::{Error, Result};
use kurbo::Point;
use num_bigint::{BigInt, Sign};
use std::f64::consts::TAU;

#[derive(Clone, Copy)]
pub(super) struct Cut {
    pub t: f64,
    pub radius: f64,
    pub(super) edge: Option<(usize, f64)>,
    positive_ray: bool,
    // A rounded parameter can lose most of the significant digits of a
    // descending line's small endpoint. Round its coordinates just once.
    point: Option<Point>,
}

impl Cut {
    pub(super) fn at(t: f64) -> Self {
        Self {
            t,
            radius: 0.,
            edge: None,
            positive_ray: false,
            point: None,
        }
    }

    fn interior(t: f64) -> Result<Self> {
        if t <= 0. || t >= 1. {
            return Err(unresolved());
        }
        Ok(Self::at(t))
    }

    pub(super) fn point(self, source: Source) -> Point {
        self.point.unwrap_or_else(|| source.point(self.t))
    }

    fn line(a: Point, b: Point, first: &BigInt, last: &BigInt) -> Result<Self> {
        // The two signed distances have opposite signs. Barycentric weights
        // are |last| and |first| in the exact common affine units.
        let sum = first.magnitude() + last.magnitude();
        let t = signed_ratio(first.magnitude().clone().into(), sum.clone())?;
        let interpolate = |x, y| {
            signed_ratio(
                units(x)? * BigInt::from(last.magnitude().clone())
                    + units(y)? * BigInt::from(first.magnitude().clone()),
                &sum << 1074_usize,
            )
        };
        Ok(Self {
            point: Some(Point::new(interpolate(a.x, b.x)?, interpolate(a.y, b.y)?)),
            ..Self::interior(t)?
        })
    }
}

pub(super) fn unresolved() -> Error {
    Error::Render("cannot separate pathtext break crossings at binary64 parameter precision".into())
}

pub(super) struct Axis {
    x: BigInt,
    y: BigInt,
    shift: BigInt,
}

impl Axis {
    pub(super) fn new(x: f64, y: f64, shift: f64) -> Result<Self> {
        Ok(Self {
            x: units(x)?,
            y: units(y)?,
            shift: units(shift)?,
        })
    }

    fn equation(&self, source: Source, level: f64) -> Result<Equation> {
        // One integer unit below is 2^-2148. This retains exact signs even
        // if the transformed controls nearly cancel against a break edge.
        let offset = (&self.shift - units(level)?) << 1074_usize;
        let value = |p: Point| -> Result<BigInt> {
            Ok(&self.x * units(p.x)? + &self.y * units(p.y)? + &offset)
        };
        Ok(match source {
            Source::Line(a, b) => Equation::Line(value(a)?, value(b)?),
            Source::Quad(q) => {
                let (a, b, c) = (value(q.p0)?, value(q.p1)?, value(q.p2)?);
                Equation::Bezier([&a * 3, &a + &b * 2, &c + &b * 2, &c * 3])
            }
            Source::Cubic(c) => {
                Equation::Bezier([value(c.p0)?, value(c.p1)?, value(c.p2)?, value(c.p3)?])
            }
            Source::Arc(s) => {
                let radius = units(s.radius())?;
                Equation::Arc([
                    &self.x * &radius,
                    &self.y * &radius,
                    value(s.center().into())?,
                ])
            }
        })
    }

    pub(super) fn crossings(
        &self,
        index: usize,
        source: Source,
        level: f64,
        cuts: &mut Vec<Cut>,
    ) -> Result<Sign> {
        let begin = cuts.len();
        let sign = match self.equation(source, level)? {
            Equation::Line(first, last) => {
                if first.sign() == Sign::NoSign {
                    return Ok(last.sign());
                }
                if last.sign() != Sign::NoSign && first.sign() != last.sign() {
                    let Source::Line(a, b) = source else {
                        unreachable!()
                    };
                    push(cuts, Cut::line(a, b, &first, &last)?)?;
                }
                first.sign()
            }
            Equation::Bezier(controls) => {
                let first = side(controls.iter());
                let count = variations(&controls);
                if count == 0 {
                    return Ok(first);
                }
                let reduction = if count > 1 { repeated(&controls) } else { None };
                match reduction {
                    Some((n, d)) => ratio(&n, &d, cuts)?,
                    None => isolate(controls, cuts)?,
                }
                first
            }
            Equation::Arc([a, b, c]) => {
                let Source::Arc(s) = source else {
                    unreachable!()
                };
                arc(&a, &b, &c, s.start_radians(), s.sweep_radians(), cuts)?
            }
        };
        for cut in &mut cuts[begin..] {
            cut.edge = Some((index, level));
        }
        Ok(sign)
    }
}

enum Equation {
    Line(BigInt, BigInt),
    Bezier([BigInt; 4]),
    Arc([BigInt; 3]),
}

fn ratio(n: &BigInt, d: &BigInt, cuts: &mut Vec<Cut>) -> Result<()> {
    if n.sign() == d.sign() && n.magnitude() < d.magnitude() {
        let t = signed_ratio(n.magnitude().clone().into(), d.magnitude().clone())?;
        push(cuts, Cut::interior(t)?)?;
    }
    Ok(())
}

fn side<'a>(mut values: impl Iterator<Item = &'a BigInt>) -> Sign {
    values
        .find(|x| x.sign() != Sign::NoSign)
        .map_or(Sign::NoSign, BigInt::sign)
}

fn variations(values: &[BigInt; 4]) -> usize {
    let mut previous = Sign::NoSign;
    let mut count = 0;
    for sign in values
        .iter()
        .map(BigInt::sign)
        .filter(|s| *s != Sign::NoSign)
    {
        if previous != Sign::NoSign && previous != sign {
            count += 1;
        }
        previous = sign;
    }
    count
}

fn power([p, q, r, s]: &[BigInt; 4]) -> [BigInt; 4] {
    let a: BigInt = s - p + (q - r) * 3;
    let b: BigInt = (p - q * 2 + r) * 3;
    let c: BigInt = (q - p) * 3;
    [p.clone(), c, b, a]
}

// Remove even roots exactly, including non-dyadic contacts. For a cubic
// a t³+b t²+c t+d with a double root r, the only crossing is -b/a-2r;
// a triple root is itself a crossing. A quadratic contact has no
// interior crossing (use the excluded parameter 0).
fn repeated(controls: &[BigInt; 4]) -> Option<(BigInt, BigInt)> {
    let [constant, c, b, a] = power(controls);
    let d = &constant;
    if a.sign() == Sign::NoSign {
        return (&c * &c == &b * d * 4).then(|| (BigInt::default(), BigInt::from(1)));
    }
    let delta = &b * &b - &a * &c * 3;
    let disc: BigInt =
        &b * &b * &c * &c - &a * &c * &c * &c * 4 - &b * &b * &b * d * 4 - &a * &a * d * d * 27
            + &a * &b * &c * d * 18;
    if disc.sign() != Sign::NoSign {
        return None;
    }
    if delta == BigInt::default() {
        Some((-b, a * 3))
    } else {
        let numerator = -&b * &delta - &a * (&a * d * 9 - &b * &c);
        Some((numerator, a * delta))
    }
}

// Bernstein sign variations bound the interior roots. Bisect with exact
// de Casteljau sums (common denominator 8), including the final split
// between adjacent floats. A root in either open half rounds to that
// endpoint; an exact midpoint rounds to even, just like signed_ratio.
// The work list avoids recursion through all the binades near zero.
fn isolate(values: [BigInt; 4], cuts: &mut Vec<Cut>) -> Result<()> {
    let mut work = Vec::new();
    push(&mut work, (values, 0_f64, 1_f64))?;
    while let Some((values, lo, hi)) = work.pop() {
        crate::operation::check()?;
        let mid = lo.midpoint(hi);
        let [a, b, c, d] = &values;
        let u = a + b;
        let v = b + c;
        let w = c + d;
        let l = &u + &v;
        let r = &v + &w;
        let m = &l + &r;
        let left = [a << 3_usize, u << 2_usize, l << 1_usize, m.clone()];
        let right = [m.clone(), r << 1_usize, w << 2_usize, d << 3_usize];
        if m.sign() == Sign::NoSign && side(left.iter().rev()) != side(right.iter()) {
            push(cuts, Cut::interior(mid)?)?;
        }
        for (half, start, end, nearest) in [(left, lo, mid, lo), (right, mid, hi, hi)] {
            let count = variations(&half);
            if count == 0 {
                continue;
            }
            if mid > lo && mid < hi {
                push(&mut work, (half, start, end))?;
            } else if count == 1 {
                push(cuts, Cut::interior(nearest)?)?;
            } else {
                return Err(unresolved());
            }
        }
    }
    Ok(())
}

// a cos θ + b sin θ + c. The exact squared-amplitude comparison decides
// whether the line misses, touches or crosses before any angle rounding.
fn arc(
    a: &BigInt,
    b: &BigInt,
    c: &BigInt,
    start: f64,
    sweep: f64,
    cuts: &mut Vec<Cut>,
) -> Result<Sign> {
    let square = a * a + b * b;
    let disc = &square - c * c;
    if disc.sign() != Sign::Plus {
        return Ok(c.sign());
    }
    if start.abs() + sweep.abs() > 4096. {
        return Err(Error::Render(
            "cannot bound arc break angle reduction".into(),
        ));
    }
    // Solve for the two unit vectors before converting to angles:
    // (-c(a,b) ± sqrt(disc)(-b,a)) / (a²+b²). Independent phase
    // differences can otherwise separate the very same corner crossing
    // by one ulp on the two axes and manufacture a spurious part.
    let leg = BigInt::from((disc.magnitude() << 128_usize).sqrt());
    let denominator = square.magnitude() << 64_usize;
    let unit = |v: BigInt| signed_ratio(v, denominator.clone());
    let ray = |q: BigInt| -> Result<_> {
        let x = unit(((-a * c) << 64_usize) - b * &q)?;
        let y = unit(((-b * c) << 64_usize) + a * &q)?;
        Ok(super::super::projected::phase(x, y))
    };
    let (minus, em) = ray(-&leg)?;
    let (plus, ep) = ray(leg)?;
    // Addition, reduction by whole turns, reconstruction and division.
    // Each term is bounded by the unwrapped angular extent plus one turn.
    let error = em.max(ep) + 8. * f64::EPSILON * (TAU + start.abs() + sweep.abs());
    let separation = (plus - minus).abs();
    if separation.min(TAU - separation) <= 2. * error {
        return Err(unresolved());
    }
    let mut first = f64::INFINITY;
    let mut sign = Sign::NoSign;
    for (dir, angle) in [(-1., minus), (1., plus)] {
        let mut travel = ((angle - start) * sweep.signum()).rem_euclid(TAU);
        if travel == 0. {
            travel = TAU;
        }
        if travel < first {
            first = travel;
            sign = if dir * sweep > 0. {
                Sign::Plus
            } else {
                Sign::Minus
            };
        }
        let mut turn = 0_u32;
        let initial = travel;
        while travel < sweep.abs() {
            crate::operation::check()?;
            let t = travel / sweep.abs();
            push(
                cuts,
                Cut {
                    radius: error / sweep.abs(),
                    positive_ray: dir > 0.,
                    ..Cut::interior(t)?
                },
            )?;
            turn += 1;
            travel = initial + f64::from(turn) * TAU;
        }
    }
    Ok(sign)
}
