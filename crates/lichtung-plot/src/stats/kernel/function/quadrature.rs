//! Adaptive integration of a nonnegative kernel shape.
//! Nested 7-point Gauss and 15-point Kronrod rules avoid sampling singular
//! endpoints. Their difference estimates local error; it is not a bound.
use crate::{Error, Result};

// Positive abscissae in descending order, with the shared center last.
// Source: Piessens et al., QUADPACK, DQK15.
const NODES: [(f64, f64, f64); 8] = [
    (0.991_455_371_120_812_6, 0.022_935_322_010_529_224, 0.),
    (
        0.949_107_912_342_758_5,
        0.063_092_092_629_978_56,
        0.129_484_966_168_869_7,
    ),
    (0.864_864_423_359_769_1, 0.104_790_010_322_250_19, 0.),
    (
        0.741_531_185_599_394_5,
        0.140_653_259_715_525_92,
        0.279_705_391_489_276_64,
    ),
    (0.586_087_235_467_691_1, 0.169_004_726_639_267_9, 0.),
    (
        0.405_845_151_377_397_2,
        0.190_350_578_064_785_42,
        0.381_830_050_505_118_9,
    ),
    (0.207_784_955_007_898_48, 0.204_432_940_075_298_89, 0.),
    (0., 0.209_482_141_084_727_82, 0.417_959_183_673_469_4),
];

#[derive(Clone, Copy)]
enum Domain {
    Finite,
    Tail { base: f64, step: f64 },
}

impl Domain {
    fn map(self, t: f64) -> (f64, f64) {
        match self {
            Self::Finite => (t, 1.),
            Self::Tail { base, step } => {
                let scale = 1. / (1. - t);
                (base + (t * scale) * step, scale * scale * step.abs())
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Interval {
    start: f64,
    end: f64,
    domain: Domain,
}

struct Estimate {
    interval: Interval,
    mass: f64,
    error: f64,
}

impl Interval {
    fn sample(
        self,
        t: f64,
        shape: &impl Fn(f64) -> Result<f64>,
        remaining: &mut usize,
    ) -> Result<f64> {
        let (u, jacobian) = self.domain.map(t);
        *remaining = remaining.checked_sub(1).ok_or_else(|| {
            Error::Data(format!("kernel integration reached max_evals near {u}").into())
        })?;
        if !u.is_finite() || !jacobian.is_finite() {
            return Err(Error::Data(
                format!("kernel tail coordinate is not representable at {t}").into(),
            ));
        }
        let value = shape(u)? * jacobian;
        if !value.is_finite() || value < 0. {
            return Err(Error::Data(
                format!("kernel integrand must be finite and nonnegative at {u}").into(),
            ));
        }
        Ok(value)
    }
    fn estimate(
        self,
        shape: &impl Fn(f64) -> Result<f64>,
        remaining: &mut usize,
    ) -> Result<Estimate> {
        let mid = self.start.midpoint(self.end);
        let half = if (self.end - self.start).is_finite() {
            (self.end - self.start) * 0.5
        } else {
            self.end * 0.5 - self.start * 0.5
        };
        // Sum in units of the largest sampled height. A narrow interval
        // can have finite mass even when twice its height overflows.
        let (mut scale, mut fine, mut coarse) = (0_f64, 0_f64, 0_f64);
        for (x, w, v) in NODES {
            let points = [
                (mid - half * x).max(self.start),
                (mid + half * x).min(self.end),
            ];
            for &t in &points[..if x == 0. { 1 } else { 2 }] {
                let value = self.sample(t, shape, remaining)?;
                if value == 0. {
                    continue;
                }
                if value > scale {
                    fine *= scale / value;
                    coarse *= scale / value;
                    scale = value;
                }
                let normalized = value / scale;
                fine += normalized * w;
                coarse += normalized * v;
            }
        }
        let area = |weight: f64| {
            if half <= 1. {
                scale * (half * weight)
            } else {
                (scale * weight) * half
            }
        };
        let mass = area(fine);
        let error = area((fine - coarse).abs());
        if !mass.is_finite() || !error.is_finite() {
            return Err(Error::Data(
                format!("kernel integral is not representable near {mid}").into(),
            ));
        }
        Ok(Estimate {
            interval: self,
            mass,
            error,
        })
    }
}

// Split at zero for compact kernels with a cusp and integrate tails
// independently. For a semi-infinite interval crossing zero, anchor the
// tail at zero so that a large finite bound cannot conceal the central mass.
pub(super) fn integrate(
    shape: impl Fn(f64) -> Result<f64>,
    lo: f64,
    hi: f64,
    atol: f64,
    rtol: f64,
    max_evals: usize,
    unbounded: bool,
) -> Result<f64> {
    let mut remaining = max_evals;
    let mut pieces: Vec<Estimate> = Vec::new();
    crate::data::source::reserve_source(&mut pieces, 2)?;
    for (a, b) in [(lo, hi.min(0.)), (lo.max(0.), hi)] {
        if a >= b {
            continue;
        }
        // On the unbounded law a very distant finite endpoint can hide
        // practically all mass from a rule on a linear interval. Reuse
        // the tail substitution up to that endpoint. Scale the distance
        // so a heavy tail remains resolvable far from the origin.
        let (base, direction) = if b <= 0. { (b, -1.) } else { (a, 1.) };
        let step = direction * base.abs().max(1.);
        let span = b - a;
        let interval = if unbounded && span / step.abs() > 8. {
            Interval {
                start: 0.,
                end: 1. / (1. + step.abs() / span),
                domain: Domain::Tail { base, step },
            }
        } else {
            Interval {
                start: a,
                end: b,
                domain: Domain::Finite,
            }
        };
        pieces.push(interval.estimate(&shape, &mut remaining)?);
    }
    if pieces.is_empty() {
        return Ok(0.);
    }
    loop {
        crate::operation::checkpoint()?;
        let mass: f64 = pieces.iter().map(|p| p.mass).sum();
        let error: f64 = pieces.iter().map(|p| p.error).sum();
        if !mass.is_finite() {
            return Err(Error::Data(
                format!("kernel integral overflow on [{lo}, {hi}]").into(),
            ));
        }
        if error <= atol + rtol * mass {
            return Ok(mass);
        }
        let i = pieces
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.error.total_cmp(&b.1.error))
            .expect("nonempty")
            .0;
        let prev = pieces[i].interval;
        let mid = prev.start.midpoint(prev.end);
        if mid <= prev.start || mid >= prev.end {
            return Err(Error::Data(
                format!(
                    "kernel integration cannot refine near {}",
                    prev.domain.map(mid).0
                )
                .into(),
            ));
        }
        let left = Interval { end: mid, ..prev };
        let right = Interval { start: mid, ..prev };
        pieces[i] = left.estimate(&shape, &mut remaining)?;
        pieces
            .try_reserve(1)
            .map_err(|err| Error::Render(format!("kernel integration storage: {err}").into()))?;
        pieces.push(right.estimate(&shape, &mut remaining)?);
    }
}
