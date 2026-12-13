//! Intersections after source affines. Only odd roots change sides;
//! strict domains additionally exclude contacts and boundary endpoints.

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
    pub(super) singular: bool,
    pub(super) bracketed: bool,
    contact: bool,
    // Oriented sinusoid solution; zero for an arc contact.
    ray: Sign,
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
            singular: false,
            bracketed: false,
            contact: false,
            ray: Sign::NoSign,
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

    pub(super) fn verifies(self, source: Source, axes: &[Axis; 2], raw: [f64; 2]) -> Result<bool> {
        if self.singular || self.bracketed {
            return Ok(false);
        }
        if let Some((i, level)) = self.edge {
            // A line's exact crossing can have a non-dyadic parameter
            // but two representable input coordinates.
            if let Equation::Line(a, b) = axes[i].equation(source, level)? {
                for j in 0..2 {
                    let Equation::Line(c, d) = axes[j].equation(source, raw[j])? else {
                        unreachable!()
                    };
                    if &a * d != &b * c {
                        return Ok(false);
                    }
                }
                return Ok(true);
            }
            if !axes[i].equals(source, self.t, level)? {
                return Ok(false);
            }
        }
        Ok(axes[0].equals(source, self.t, raw[0])? && axes[1].equals(source, self.t, raw[1])?)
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
    Error::Render("cannot separate pathtext crossings at binary64 parameter precision".into())
}

// A non-finite level denotes the pre-inverse zero, never a primary
// coordinate. Keep the equation available for exact common-root tests.
pub(super) const POLE: f64 = f64::INFINITY;

pub(super) struct Axis {
    x: BigInt,
    y: BigInt,
    shift: BigInt,
    denominator: BigInt,
    pub(super) reciprocal: Option<(f64, bool)>,
}

impl Axis {
    // The two scale inputs share a positive denominator, including when
    // an inverse unit scale is negative or has no finite binary expansion.
    // This preserves exact signs, input equality and mixed CSS rows.
    pub(super) fn pair(
        rows: [[f64; 3]; 2],
        conversions: [Option<(f64, f64)>; 2],
    ) -> Result<[Self; 2]> {
        let mut denominator = BigInt::from(1);
        let mut weights = [BigInt::from(1), BigInt::from(1)];
        for (i, conversion) in conversions.iter().enumerate() {
            if let Some((scale, _)) = conversion {
                let factor = units(scale.abs())?;
                let bits = factor.trailing_zeros().expect("nonzero scale").min(1074);
                let divisor = factor >> bits;
                denominator *= &divisor;
                weights[i] *= units(scale.signum())? >> bits;
                weights[1 - i] *= divisor;
            }
        }
        let row = |i: usize| -> Result<Self> {
            let [x, y, shift] = rows[i];
            let offset = conversions[i].map_or(0., |(_, offset)| offset);
            Ok(Self {
                x: units(x)? * &weights[i],
                y: units(y)? * &weights[i],
                shift: (units(shift)? - units(offset)?) * &weights[i],
                denominator: denominator.clone(),
                reciprocal: None,
            })
        };
        Ok([row(0)?, row(1)?])
    }

    /// Compose one mixed linear CSS row with the source rows, retaining
    /// the exact binary products through cancellation at a panel corner.
    pub(super) fn page(
        raw: &[Self],
        origins: [f64; 2],
        row: [f64; 3],
        cancelled: bool,
    ) -> Result<Self> {
        let [u, v, w] = row;
        let (u, v) = (units(u)?, units(v)?);
        let den = &raw[0].denominator;
        let denominator = den << 1074_usize;
        let offset =
            units(w)? * &denominator - (units(origins[0])? * &u + units(origins[1])? * &v) * den;
        // Equal scale images can have different source denominators.
        // Only the origins and page translation survive cancellation.
        let combine = |a: &BigInt, b: &BigInt| {
            if cancelled {
                BigInt::default()
            } else {
                a * &u + b * &v
            }
        };
        Ok(Self {
            x: combine(&raw[0].x, &raw[1].x),
            y: combine(&raw[0].y, &raw[1].y),
            shift: offset + combine(&raw[0].shift, &raw[1].shift),
            denominator,
            reciprocal: None,
        })
    }

    /// A mixed row can still be inverted on a nonlinear guide if one
    /// of its inputs is identically constant, not just equal at its ends.
    pub(super) fn constant(&self, source: Source) -> Result<bool> {
        Ok(match self.raw_equation(source, 0.)? {
            Equation::Line(a, b) => a == b,
            Equation::Bezier(p) => p.iter().all(|v| *v == p[0]),
            Equation::Arc([a, b, _]) => a.sign() == Sign::NoSign && b.sign() == Sign::NoSign,
        })
    }

    pub(super) fn same_input(raw: &[Self], source: Source) -> Result<bool> {
        match (raw[0].reciprocal, raw[1].reciprocal) {
            (None, None) => {
                Ok(raw[0].raw_equation(source, 0.)? == raw[1].raw_equation(source, 0.)?)
            }
            (Some((a, _)), Some((b, _))) => {
                // a/u == b/v exactly when b*u - a*v vanishes identically.
                let difference = Self::page(raw, [0., 0.], [b, -a, 0.], false)?;
                Ok(match difference.raw_equation(source, 0.)? {
                    Equation::Line(x, y) => x.sign() == Sign::NoSign && y.sign() == Sign::NoSign,
                    Equation::Bezier(v) => v.iter().all(|n| n.sign() == Sign::NoSign),
                    Equation::Arc(v) => v.iter().all(|n| n.sign() == Sign::NoSign),
                })
            }
            _ => Ok(false),
        }
    }

    // Verify an input at an exact binary parameter, e.g. when a mixed
    // panel edge goes through a source endpoint or a SymLog threshold.
    fn equals(&self, source: Source, t: f64, level: f64) -> Result<bool> {
        let value = match self.equation(source, level)? {
            Equation::Line(a, b) => (&a << 1074_usize) + (b - &a) * units(t)?,
            Equation::Bezier(p) => {
                let [a, b, c, d] = power(&p);
                let u = units(t)?;
                ((d * &u + (c << 1074_usize)) * &u + (b << 2148_usize)) * u + (a << 3222_usize)
            }
            Equation::Arc([a, _, c]) => {
                let Source::Arc(s) = source else {
                    unreachable!()
                };
                if s.start_radians() != 0. || !(t == 0. || t >= 1. && s.sweep_radians() % TAU == 0.)
                {
                    return Ok(false);
                }
                a + c
            }
        };
        Ok(value.sign() == Sign::NoSign)
    }

    fn equation(&self, source: Source, level: f64) -> Result<Equation> {
        let Some((constant, negative)) = self.reciprocal else {
            return self.raw_equation(source, level);
        };
        if level.is_infinite() {
            return self.raw_equation(source, 0.);
        }
        // On one arm, sign(c/u - L) = sign(u) * sign(c - L*u).
        // A level on the opposite arm is unreachable: keep its sign
        // constant even outside this arm when sweeping the whole command.
        let numerator = if negative { -constant } else { constant };
        let factor = if level.is_sign_negative() == numerator.is_sign_negative() {
            units(if negative { level } else { -level })?
        } else {
            BigInt::default()
        };
        let denominator = &self.denominator << 1074_usize;
        Self {
            x: &self.x * &factor,
            y: &self.y * &factor,
            shift: &self.shift * factor + units(numerator)? * &denominator,
            denominator,
            reciprocal: None,
        }
        .raw_equation(source, 0.)
    }

    fn raw_equation(&self, source: Source, level: f64) -> Result<Equation> {
        // One integer unit below is 2^-2148 / denominator.
        let offset = (&self.shift - units(level)? * &self.denominator) << 1074_usize;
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
        self.intersections(index, source, level, false, cuts)
    }

    fn intersections(
        &self,
        index: usize,
        source: Source,
        level: f64,
        strict: bool,
        cuts: &mut Vec<Cut>,
    ) -> Result<Sign> {
        let begin = cuts.len();
        let equation = self.equation(source, level)?;
        if strict {
            let ends = match &equation {
                Equation::Line(a, b) => Some([a, b]),
                Equation::Bezier(p) => Some([&p[0], &p[3]]),
                Equation::Arc(_) => None,
            };
            if let Some(ends) = ends {
                for (t, v) in [0., 1.].into_iter().zip(ends) {
                    if v.sign() == Sign::NoSign {
                        push(
                            cuts,
                            Cut {
                                contact: true,
                                ..Cut::at(t)
                            },
                        )?;
                    }
                }
            }
        }
        let sign = match equation {
            Equation::Line(first, last) => {
                if first.sign() != Sign::NoSign
                    && last.sign() != Sign::NoSign
                    && first.sign() != last.sign()
                {
                    let Source::Line(a, b) = source else {
                        unreachable!()
                    };
                    push(cuts, Cut::line(a, b, &first, &last)?)?;
                }
                side([&first, &last].into_iter())
            }
            Equation::Bezier(controls) => {
                let first = side(controls.iter());
                let count = variations(&controls);
                if count > 0 {
                    let reduction = if count > 1 { repeated(&controls) } else { None };
                    match reduction {
                        Some((n, d)) => {
                            ratio(&n, &d, false, cuts)?;
                            if strict {
                                if let Some((n, d)) = contact(&controls) {
                                    ratio(&n, &d, true, cuts)?;
                                }
                            }
                        }
                        None => isolate(controls, cuts)?,
                    }
                }
                first
            }
            Equation::Arc([a, b, c]) => {
                let Source::Arc(s) = source else {
                    unreachable!()
                };
                arc(
                    &a,
                    &b,
                    &c,
                    s.start_radians(),
                    s.sweep_radians(),
                    strict,
                    cuts,
                )?
            }
        };
        for cut in &mut cuts[begin..] {
            cut.edge = Some((index, level));
            cut.singular = strict;
        }
        Ok(sign)
    }

    /// Remove the complement of one half-space. A strict boundary
    /// removes even an isolated point without flipping either neighbor.
    pub(super) fn exclude(
        &self,
        index: usize,
        source: Source,
        level: f64,
        keep: Sign,
        strict: bool,
        hidden: &mut Vec<std::ops::Range<Cut>>,
    ) -> Result<()> {
        let mut cuts = Vec::new();
        let sign = self.intersections(index, source, level, strict, &mut cuts)?;
        if sign == Sign::NoSign {
            if strict {
                push(hidden, Cut::at(0.)..Cut::at(1.))?;
            }
            return Ok(());
        }
        cuts.sort_unstable_by(|a, b| a.t.total_cmp(&b.t));
        let mut outside = sign != keep;
        let mut start = Cut::at(0.);
        let mut previous: Option<Cut> = None;
        for end in cuts {
            crate::operation::check()?;
            if previous.is_some_and(|c| end.t - c.t <= end.radius + c.radius) {
                return Err(unresolved());
            }
            previous = Some(end);
            if end.contact {
                if !outside {
                    push(hidden, end..end)?;
                }
            } else {
                if outside {
                    push(hidden, start..end)?;
                }
                start = end;
                outside = !outside;
            }
        }
        if outside {
            push(hidden, start..Cut::at(1.))?;
        }
        Ok(())
    }
}

#[derive(PartialEq)]
enum Equation {
    Line(BigInt, BigInt),
    Bezier([BigInt; 4]),
    Arc([BigInt; 3]),
}

fn ratio(n: &BigInt, d: &BigInt, contact: bool, cuts: &mut Vec<Cut>) -> Result<()> {
    if n.sign() == d.sign() && n.magnitude() < d.magnitude() {
        let t = signed_ratio(n.magnitude().clone().into(), d.magnitude().clone())?;
        push(
            cuts,
            Cut {
                contact,
                ..Cut::interior(t)?
            },
        )?;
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

// Called only for a vanishing discriminant. The double root is rational;
// a triple root was already counted as an odd crossing.
fn contact(controls: &[BigInt; 4]) -> Option<(BigInt, BigInt)> {
    let [d, c, b, a] = power(controls);
    if a.sign() == Sign::NoSign {
        return (b.sign() != Sign::NoSign).then(|| (-c, b * 2));
    }
    let delta: BigInt = &b * &b - &a * &c * 3;
    (delta.sign() != Sign::NoSign).then(|| (a * d * 9 - b * c, delta * 2))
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
    strict: bool,
    cuts: &mut Vec<Cut>,
) -> Result<Sign> {
    let square = a * a + b * b;
    let disc = &square - c * c;
    let tangent = disc.sign() == Sign::NoSign;
    if disc.sign() == Sign::Minus || tangent && (!strict || square.sign() == Sign::NoSign) {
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
    if !tangent && separation.min(TAU - separation) <= 2. * error {
        return Err(unresolved());
    }
    let mut first = f64::INFINITY;
    let mut sign = Sign::NoSign;
    for (dir, angle) in [(-1., minus), (1., plus)] {
        let mut travel = ((angle - start) * sweep.signum()).rem_euclid(TAU);
        if travel == 0. {
            if strict {
                push(
                    cuts,
                    Cut {
                        contact: true,
                        ..Cut::at(0.)
                    },
                )?;
            }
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
            if strict && (travel <= error || sweep.abs() - travel <= error) {
                return Err(unresolved());
            }
            let t = travel / sweep.abs();
            push(
                cuts,
                Cut {
                    radius: error / sweep.abs(),
                    contact: tangent,
                    ray: if tangent {
                        Sign::NoSign
                    } else if dir > 0. {
                        Sign::Plus
                    } else {
                        Sign::Minus
                    },
                    ..Cut::interior(t)?
                },
            )?;
            turn += 1;
            travel = initial + f64::from(turn) * TAU;
        }
        if strict && travel <= sweep.abs() {
            push(
                cuts,
                Cut {
                    contact: true,
                    ..Cut::at(1.)
                },
            )?;
        } else if strict && travel - sweep.abs() <= error {
            return Err(unresolved());
        }
        if tangent {
            return Ok(c.sign());
        }
    }
    Ok(sign)
}
