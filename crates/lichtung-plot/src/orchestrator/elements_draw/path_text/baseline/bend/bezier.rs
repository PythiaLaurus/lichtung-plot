//! Inverse travel and regularity of one native affine Bézier span.
//! The selected edge (including any prior regularity split) owns its
//! length. Refine only the inverse inside it, never the layout stations.

use super::super::{bezier_length, endpoint_velocity, Factor, Source, ACCURACY};
use super::unsupported;
use crate::numeric::interval::Interval as I;
use crate::Result;
use kurbo::{CubicBez, ParamCurve, ParamCurveDeriv, Point, Vec2};

#[derive(Clone, Copy)]
pub(super) struct Bezier {
    pub cubic: CubicBez,
    pub length: f64,
    pub offset: f64,
}

impl Bezier {
    // P'=h V. The scalar factor cancels in the turning rate, but not
    // in the source speed. At h=0 the parallel can still be regular.
    fn motion(&self, t: f64) -> Option<(Vec2, f64, f64)> {
        let (v, cross, h) =
            if let Some((factor, [a, b])) = endpoint_velocity(self.cubic, |p, q, k| (q - p) * k) {
                let h = match factor {
                    Factor::T => t,
                    Factor::OneMinusT => 1. - t,
                };
                (a * (1. - t) + b * t, a.cross(b), h)
            } else {
                let velocity = self.cubic.deriv();
                let v = velocity.eval(t).to_vec2();
                (v, v.cross(velocity.deriv().eval(t).to_vec2()), 1.)
            };
        let rate = cross / v.hypot2();
        let speed = h * v.hypot() + self.offset * rate;
        (speed > 0. && speed.is_finite()).then_some((v, speed, rate / speed))
    }

    // Safeguarded Newton uses the derivative of the same offset length
    // as placement. A flat derivative can only request a bisection.
    fn inverse(&self, s: f64) -> Result<f64> {
        const EPS: f64 = ACCURACY / 1024.;
        if s <= 0. {
            return Ok(0.);
        }
        if s >= self.length {
            return Ok(1.);
        }
        let (mut lo, mut hi) = (0., 1.);
        let mut t = s / self.length;
        for _ in 0..64 {
            crate::operation::check()?;
            let residual = bezier_length(self.cubic, t, self.offset, EPS) - s;
            if residual.abs() <= EPS {
                return Ok(t);
            }
            if residual < 0. {
                lo = t;
            } else {
                hi = t;
            }
            t = self
                .motion(t)
                .map(|(_, speed, _)| t - residual / speed)
                .filter(|&next| lo < next && next < hi)
                .unwrap_or_else(|| lo.midpoint(hi));
        }
        Err(unsupported(&format!(
            "cannot resolve Bézier mileage {s} at t={lo}..{hi}"
        )))
    }

    pub(super) fn frame(&self, s: f64) -> Result<(Point, Vec2, f64)> {
        let t = self.inverse(s)?;
        let (v, _, k) = self.motion(t).ok_or_else(|| {
            unsupported(&format!(
                "undefined Bézier normal or offset curvature at t={t}"
            ))
        })?;
        Ok((self.cubic.eval(t), v.normalize(), k))
    }

    pub(super) fn bounds(&self, lo: f64, hi: f64) -> Result<Option<[I; 4]>> {
        let t = I {
            low: self.inverse(lo)?,
            high: self.inverse(hi)?,
        };
        Ok(Source::Cubic(self.cubic).curvature_bounds(t, self.offset))
    }
}
