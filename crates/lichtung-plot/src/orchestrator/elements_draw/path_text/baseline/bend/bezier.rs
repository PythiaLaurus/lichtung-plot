//! Inverse travel and regularity of one native affine Bézier span.
//! The selected edge (including any prior regularity split) owns its
//! length. Refine only the inverse inside it, never the layout stations.

use super::super::{bezier_length, endpoint_velocity, left, Factor, Source, ACCURACY};
use super::unsupported;
use crate::numeric::interval::Interval as I;
use crate::Result;
use kurbo::{CubicBez, ParamCurve, ParamCurveDeriv, PathSeg, Point, Vec2};

#[derive(Clone, Copy)]
pub(super) struct Bezier {
    pub cubic: CubicBez,
    pub length: f64,
    pub offset: f64,
    pub sign: f64,
    pub pivot: Vec2,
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

    fn distance(&self, x: f64) -> f64 {
        if self.sign > 0. {
            x
        } else {
            self.length - x
        }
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

    pub(super) fn point(&self, x: f64, y: f64) -> Result<(Point, Vec2, f64)> {
        let t = self.inverse(self.distance(x))?;
        let (v, _, k) = self.motion(t).ok_or_else(|| {
            unsupported(&format!(
                "undefined Bézier normal or offset curvature at t={t}"
            ))
        })?;
        let v = v.normalize();
        let p = self.cubic.eval(t) - self.pivot + left(v) * (self.offset - self.sign * y);
        Ok((p, v * self.sign, k * self.sign))
    }

    pub(super) fn bounds(&self, start: f64, seg: PathSeg, ink: bool) -> Result<Option<[f64; 4]>> {
        // Invert the whole x range, including interior extrema. Enlarge
        // in mileage, not parameter: Q speed need not be close to uniform.
        use kurbo::Shape;
        let rect = seg.bounding_box();
        let a = self.distance(rect.x0 - start);
        let b = self.distance(rect.x1 - start);
        let t = I {
            low: self.inverse(a.min(b) - ACCURACY)?,
            high: self.inverse(a.max(b) + ACCURACY)?,
        };
        let Some(mut k) = Source::Cubic(self.cubic).curvature_bounds(t, self.offset) else {
            return Ok(None);
        };
        if ink {
            if self.sign < 0. {
                k[0] = k[0].neg();
            }
            let product = k[0].mul(I {
                low: rect.y0,
                high: rect.y1,
            });
            if product.high >= 1. {
                // An enclosure can straddle the limit even though the
                // contour does not. Only reject a witnessed fold here.
                for p in [seg.start(), seg.end()] {
                    let (_, _, curvature) = self.point(p.x - start, p.y)?;
                    if curvature * p.y >= 1. {
                        return Err(unsupported(&format!(
                            "Bézier curvature folds the normal map at pen ({}, {})",
                            p.x, p.y
                        )));
                    }
                }
                return Ok(None);
            }
        }
        Ok(Some(k.map(|i| i.low.abs().max(i.high.abs()))))
    }
}
