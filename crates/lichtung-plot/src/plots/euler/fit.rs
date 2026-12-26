//! Deterministic pattern search on actual exclusive region shares.
use super::{EulerShape, EulerSpec, EulerStatus};
use crate::{
    operation,
    render::region::ellipses::{integrate, Ellipse, Integral},
    Error, Result,
};
use std::f64::consts::{PI, TAU};

type Shapes = Vec<(usize, Ellipse)>;

pub(super) struct Solution {
    pub shapes: Shapes,
    pub integral: Integral,
    pub status: EulerStatus,
    pub iterations: usize,
}

pub(super) fn evaluate(
    shapes: &[(usize, Ellipse)],
    spec: &EulerSpec,
    draw: bool,
) -> Result<Integral> {
    integrate(
        shapes,
        (spec.area_tolerance * 0.01).min(if draw { 1e-9 } else { 1e-6 }),
        draw,
    )
}

fn circle(x: f64, y: f64, r: f64) -> Ellipse {
    Ellipse {
        x,
        y,
        a: r,
        b: r,
        degrees: 0.,
    }
}

fn schematic(n: usize, shape: EulerShape) -> Result<Shapes> {
    let mut v = Vec::new();
    match n {
        1 => v.push(circle(0., 0., 1.)),
        2 => v.extend([circle(-0.52, 0., 1.), circle(0.52, 0., 1.)]),
        3 => v.extend([
            circle(-0.55, 0., 1.),
            circle(0.55, 0., 1.),
            circle(0., -0.95, 1.),
        ]),
        4 if shape == EulerShape::Ellipse => {
            for (x, y, degrees) in [
                (-0.15, 0., -45.),
                (0.15, 0., 45.),
                (-0.1, 0.5, 45.),
                (0.1, 0.5, -45.),
            ] {
                v.push(Ellipse {
                    x,
                    y,
                    a: 2.,
                    b: 0.6,
                    degrees,
                });
            }
        }
        _ => {
            return Err(Error::Data(
                format!("no complete {shape:?} Venn layout for {n} sets; supply keyed polygons")
                    .into(),
            ))
        }
    }
    Ok(v.into_iter().enumerate().collect())
}

// Invert the monotone two-circle lens area for the initial distances.
// This scalar inversion is independent of the multivariate search budget.
fn distance(a: f64, b: f64, overlap: f64) -> f64 {
    if overlap <= 0. {
        return a + b + 0.09;
    }
    if overlap >= PI * a.min(b).powi(2) * (1. - 8. * f64::EPSILON) {
        return 0.;
    }
    let (mut left, mut right) = ((a - b).abs(), a + b);
    for _ in 0..58 {
        let d = left.midpoint(right);
        let segment = |r: f64, s: f64| {
            let t = ((d * d + r * r - s * s) / (2. * d * r))
                .clamp(-1., 1.)
                .acos();
            r * r * (t - t.sin() * t.cos())
        };
        if segment(a, b) + segment(b, a) > overlap {
            left = d;
        } else {
            right = d;
        }
    }
    left.midpoint(right)
}

fn initial(weights: &[f64], set_count: usize, seed: u64) -> Result<Shapes> {
    let sum = |bits: usize| {
        weights
            .iter()
            .enumerate()
            .filter_map(|(index, weight)| (index & bits == bits).then_some(*weight))
            .sum::<f64>()
    };
    let mut shapes = Vec::new();
    for index in 0..set_count {
        operation::check()?;
        let r = (sum(1 << index) / PI).sqrt();
        if r > 0. {
            shapes.push((index, circle(0., 0., r)));
        }
    }
    if shapes.is_empty() {
        return Err(Error::Data(
            "Euler proportions require positive union mass".into(),
        ));
    }
    let dist = |index: usize, slot: usize| {
        let (first_key, a) = shapes[index];
        let (second_key, b) = shapes[slot];
        distance(a.a, b.a, sum((1 << first_key) | (1 << second_key)))
    };
    let mut xy = vec![(0., 0.); shapes.len()];
    let mut right = shapes[0].1.a;
    for slot in 1..shapes.len() {
        let (index, b) = shapes[slot];
        let other = shapes[..slot]
            .iter()
            .position(|(k, _)| sum((1 << index) | (1 << k)) > 0.);
        let angle = TAU * f64::from(u32::try_from(slot).unwrap()) * 0.381_966_011_25;
        let pos = match other {
            None => (right + 0.09 + b.a, 0.),
            Some(_) if slot == 1 => (dist(0, 1), 0.),
            Some(_) if slot == 2 && xy[1].0 > 1e-12 => {
                let (a, b, d) = (dist(0, 2), dist(1, 2), xy[1].0);
                let x = ((d * d + a * a - b * b) / (2. * d)).clamp(-a, a);
                (x, (a * a - x * x).max(0.).sqrt())
            }
            Some(k) => (
                xy[k].0 + dist(k, slot) * angle.cos(),
                xy[k].1 + dist(k, slot) * angle.sin(),
            ),
        };
        right = right.max(pos.0 + b.a);
        xy[slot] = pos;
    }
    let turn = f64::from(u32::try_from(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32).unwrap())
        / f64::from(u32::MAX)
        * TAU;
    let (s, c) = turn.sin_cos();
    for ((_, ellipse), (x, y)) in shapes.iter_mut().zip(xy) {
        ellipse.x = x * c - y * s;
        ellipse.y = x * s + y * c;
    }
    Ok(shapes)
}

fn score(i: &Integral, w: &[f64]) -> (f64, f64) {
    let total = i.faces.values().map(|f| f.area).sum::<f64>();
    let mut diag = 0_f64;
    let mut loss = 0.;
    for (m, &target) in w.iter().enumerate().skip(1) {
        let d = (target - i.faces.get(&m).map_or(0., |f| f.area / total)).abs();
        diag = diag.max(d);
        loss += d * d;
    }
    (diag, loss + diag * diag)
}

fn perturb(e: &mut Ellipse, d: usize, h: f64) {
    match d {
        0 => e.x += h,
        1 => e.y += h,
        2 => {
            e.a *= h.exp();
            e.b *= h.exp();
        }
        3 => {
            e.a *= h.exp();
            e.b /= h.exp();
        }
        _ => e.degrees += h * 120.,
    }
}

pub(super) fn solve(
    weights: Option<&[f64]>,
    set_count: usize,
    spec: &EulerSpec,
) -> Result<Solution> {
    let Some(weights) = weights else {
        let shapes = schematic(set_count, spec.shape)?;
        return Ok(Solution {
            integral: evaluate(&shapes, spec, true)?,
            shapes,
            status: EulerStatus::Schematic,
            iterations: 0,
        });
    };
    let mut shapes = initial(weights, set_count, spec.seed)?;
    let count = shapes.len();
    let max_regions = if spec.shape == EulerShape::Circle {
        count * (count - 1) + 1
    } else {
        2 * count * (count - 1) + 1
    };
    let infeasible = weights.iter().filter(|&&v| v > spec.area_tolerance).count() > max_regions;
    if infeasible && !spec.allow_approximate {
        return Err(Error::Data("Euler fit infeasible: required positive regions exceed the planar arrangement bound for the selected shape".into()));
    }
    let mut integral = evaluate(&shapes, spec, true)?;
    let (mut diag, mut loss) = score(&integral, weights);
    let dims = if spec.shape == EulerShape::Circle {
        3
    } else {
        5
    };
    let cycle = dims * count * 2;
    let mut step = 0.12;
    let mut stalled = 0;
    let mut iterations = 1;
    let status = loop {
        operation::check()?;
        if diag + integral.share_error <= spec.area_tolerance {
            break EulerStatus::Tolerance;
        }
        if iterations >= spec.max_iterations {
            break EulerStatus::IterationLimit;
        }
        if stalled >= cycle {
            step *= 0.5;
            stalled = 0;
            if step < 1e-7 {
                break EulerStatus::Stalled;
            }
        }
        let direction = (iterations - 1) % cycle;
        let mut trial = shapes.clone();
        let ellipse = &mut trial[direction / 2 / dims].1;
        perturb(
            ellipse,
            direction / 2 % dims,
            if direction.is_multiple_of(2) {
                step
            } else {
                -step
            },
        );
        iterations += 1;
        stalled += 1;
        if ellipse.a.min(ellipse.b) < 1e-12 || ellipse.a.max(ellipse.b) > 10. {
            continue;
        }
        let candidate = evaluate(&trial, spec, false)?;
        let (_, new_loss) = score(&candidate, weights);
        if new_loss < loss {
            let actual = evaluate(&trial, spec, true)?;
            let (trial_diag, trial_loss) = score(&actual, weights);
            if trial_loss < loss {
                shapes = trial;
                integral = actual;
                loss = trial_loss;
                diag = trial_diag;
                stalled = 0;
            }
        }
    };
    Ok(Solution {
        shapes,
        integral,
        status: if infeasible {
            EulerStatus::Infeasible
        } else {
            status
        },
        iterations,
    })
}
