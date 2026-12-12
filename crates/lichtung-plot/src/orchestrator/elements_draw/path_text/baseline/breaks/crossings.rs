//! Crossings of a raw open break boundary after source affines. Only odd
//! roots change membership. The sign immediately after t=0 plus the ordered
//! crossings determines every open cell, including tangencies from inside.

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
    // A rounded parameter can lose most of the significant digits of a
    // descending line's small endpoint. Round its coordinates just once.
    point: Option<Point>,
}

impl Cut {
    pub(super) fn at(t: f64) -> Self {
        Self {
            t,
            radius: 0.,
            point: None,
        }
    }

    pub(super) fn point(self, source: Source) -> Point {
        self.point.unwrap_or_else(|| source.point(self.t))
    }

    fn line(a: Point, b: Point, first: &BigInt, last: &BigInt) -> Result<Self> {
        // The two signed distances have opposite signs. Barycentric weights
        // are |last| and |first| in the exact common affine units.
        let sum = first.magnitude() + last.magnitude();
        let t = signed_ratio(first.magnitude().clone().into(), sum.clone())?;
        if t <= 0. || t >= 1. {
            return Err(unresolved());
        }
        let interpolate = |x, y| {
            signed_ratio(
                units(x)? * BigInt::from(last.magnitude().clone())
                    + units(y)? * BigInt::from(first.magnitude().clone()),
                &sum << 1074_usize,
            )
        };
        Ok(Self {
            t,
            radius: 0.,
            point: Some(Point::new(interpolate(a.x, b.x)?, interpolate(a.y, b.y)?)),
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

    pub(super) fn crossings(
        &self,
        source: Source,
        level: f64,
        cuts: &mut Vec<Cut>,
    ) -> Result<Sign> {
        // One integer unit below is 2^-2148. This retains exact signs even
        // if the transformed controls nearly cancel against a break edge.
        let offset = (&self.shift - units(level)?) << 1074_usize;
        let value = |p: Point| -> Result<BigInt> {
            Ok(&self.x * units(p.x)? + &self.y * units(p.y)? + &offset)
        };
        let controls = match source {
            Source::Line(a, b) => {
                let (first, last) = (value(a)?, value(b)?);
                if first.sign() == Sign::NoSign {
                    return Ok(last.sign());
                }
                if last.sign() != Sign::NoSign && first.sign() != last.sign() {
                    push(cuts, Cut::line(a, b, &first, &last)?)?;
                }
                return Ok(first.sign());
            }
            Source::Quad(q) => {
                let (a, b, c) = (value(q.p0)?, value(q.p1)?, value(q.p2)?);
                [&a * 3, &a + &b * 2, &c + &b * 2, &c * 3]
            }
            Source::Cubic(c) => [value(c.p0)?, value(c.p1)?, value(c.p2)?, value(c.p3)?],
            Source::Arc(s) => {
                let radius = units(s.radius())?;
                return arc(
                    &(&self.x * &radius),
                    &(&self.y * &radius),
                    &value(s.center().into())?,
                    s.start_radians(),
                    s.sweep_radians(),
                    cuts,
                );
            }
        };
        let first = side(controls.iter());
        if variations(&controls) > 1 && repeated(&controls, cuts)? {
            return Ok(first);
        }
        isolate(&controls, 0., 1., cuts)?;
        Ok(first)
    }
}

fn ratio(n: &BigInt, d: &BigInt, cuts: &mut Vec<Cut>) -> Result<()> {
    if n.sign() == d.sign() && n.magnitude() < d.magnitude() {
        let t = signed_ratio(n.magnitude().clone().into(), d.magnitude().clone())?;
        if t <= 0. || t >= 1. {
            return Err(unresolved());
        }
        push(cuts, Cut::at(t))?;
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

// Remove even roots exactly, including non-dyadic contacts. For a cubic
// a t³+b t²+c t+d with a double root r, the only crossing is -b/a-2r;
// a triple root is itself a crossing.
fn repeated([p, q, r, s]: &[BigInt; 4], cuts: &mut Vec<Cut>) -> Result<bool> {
    let a: BigInt = s - p + (q - r) * 3;
    let b: BigInt = (p - q * 2 + r) * 3;
    let c: BigInt = (q - p) * 3;
    let d = p;
    if a.sign() == Sign::NoSign {
        return Ok(&c * &c == &b * d * 4);
    }
    let delta = &b * &b - &a * &c * 3;
    let disc: BigInt =
        &b * &b * &c * &c - &a * &c * &c * &c * 4 - &b * &b * &b * d * 4 - &a * &a * d * d * 27
            + &a * &b * &c * d * 18;
    if disc.sign() != Sign::NoSign {
        return Ok(false);
    }
    if delta == BigInt::default() {
        ratio(&(-b), &(a * 3), cuts)?;
    } else {
        let numerator = -&b * &delta - &a * (&a * d * 9 - &b * &c);
        ratio(&numerator, &(&a * delta), cuts)?;
    }
    Ok(true)
}

// Bernstein sign variations bound the number of interior roots. Bisect
// with exact de Casteljau sums (common denominator 8), never by sampling.
fn isolate(values: &[BigInt; 4], lo: f64, hi: f64, cuts: &mut Vec<Cut>) -> Result<()> {
    let count = variations(values);
    if count == 0 {
        return Ok(());
    }
    crate::operation::check()?;
    let mid = lo.midpoint(hi);
    if hi - lo <= f64::EPSILON {
        if count != 1 || mid <= lo || mid >= hi {
            return Err(unresolved());
        }
        return push(
            cuts,
            Cut {
                radius: 0.5 * (hi - lo),
                ..Cut::at(mid)
            },
        );
    }
    let [a, b, c, d] = values;
    let u = a + b;
    let v = b + c;
    let w = c + d;
    let l = &u + &v;
    let r = &v + &w;
    let m = &l + &r;
    let left = [a << 3_usize, u << 2_usize, l << 1_usize, m.clone()];
    let right = [m.clone(), r << 1_usize, w << 2_usize, d << 3_usize];
    isolate(&left, lo, mid, cuts)?;
    if m.sign() == Sign::NoSign && side(left.iter().rev()) != side(right.iter()) {
        push(cuts, Cut::at(mid))?;
    }
    isolate(&right, mid, hi, cuts)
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
            if t <= 0. || t >= 1. {
                return Err(unresolved());
            }
            push(
                cuts,
                Cut {
                    radius: error / sweep.abs(),
                    ..Cut::at(t)
                },
            )?;
            turn += 1;
            travel = initial + f64::from(turn) * TAU;
        }
    }
    Ok(sign)
}
