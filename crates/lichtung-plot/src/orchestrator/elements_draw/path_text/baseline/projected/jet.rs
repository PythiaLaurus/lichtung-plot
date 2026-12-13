//! Interval Taylor coefficients over an entire parameter interval. Entry k
//! encloses f^(k)/k!, so products are ordinary truncated convolutions.

use super::Branch;
use crate::coordinates::AxisScale;
use crate::numeric::interval::Interval as I;

#[derive(Clone, Copy)]
pub(super) struct Jet(pub [I; 5]);

pub(super) fn exact(x: f64) -> I {
    I { low: x, high: x }
}

impl Jet {
    pub(super) fn constant(x: f64) -> Self {
        Self([exact(x), I::ZERO, I::ZERO, I::ZERO, I::ZERO])
    }

    // Each differentiation consumes one valid order at the high end.
    pub(super) fn derivative(self) -> Self {
        let [_, a, b, c, d] = self.0;
        Self([
            a,
            b.mul(exact(2.)),
            c.mul(exact(3.)),
            d.mul(exact(4.)),
            I::ZERO,
        ])
    }

    pub(super) fn add(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i].add(other.0[i])))
    }

    pub(super) fn scale(self, k: f64) -> Self {
        Self(self.0.map(|x| x.mul(exact(k))))
    }

    pub(super) fn mul(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| convolution(self, other, 0..=i, i)))
    }

    // Solve q*b = self or q*q = self in increasing degree.
    pub(super) fn divide(self, b: Self) -> Option<Self> {
        if !b.0[0].low.is_finite() || b.0[0].low <= 0. {
            return None;
        }
        let mut q = Self::constant(0.);
        for i in 0..5 {
            let rest = convolution(b, q, 1..=i, i);
            q.0[i] = self.0[i].add(rest.neg()).div_positive(b.0[0]);
        }
        Some(q)
    }

    pub(super) fn sqrt(self) -> Option<Self> {
        if !self.0[0].low.is_finite() || self.0[0].low <= 0. {
            return None;
        }
        let mut q = Self::constant(0.);
        q.0[0] = self.0[0].sqrt();
        let divisor = q.0[0].mul(exact(2.));
        for i in 1..5 {
            let rest = convolution(q, q, 1..i, i);
            q.0[i] = self.0[i].add(rest.neg()).div_positive(divisor);
        }
        Some(q)
    }

    // Apply the analytic scale derivative, not a difference of two rounded
    // mark positions. No interval may straddle a domain boundary or a kink.
    pub(super) fn scaled_velocity(
        self,
        v: Self,
        scale: &AxisScale,
        branch: Branch,
    ) -> Option<Self> {
        match *scale {
            AxisScale::Linear => Some(v),
            AxisScale::Log10 => Some(v.divide(self)?.scale(std::f64::consts::LOG10_E)),
            AxisScale::Log { base } => Some(v.divide(self)?.scale(base.ln().recip())),
            AxisScale::Logit => {
                let complement = Self::constant(1.).add(self.scale(-1.));
                Some(v.divide(self)?.divide(complement)?)
            }
            AxisScale::Asinh { linear_width: w } => {
                v.divide(self.mul(self).add(Self::constant(w * w)).sqrt()?)
            }
            AxisScale::SymLog {
                linthresh: h,
                linscale,
                base,
            } => match branch {
                // Both endpoints use the branch of the open interval.
                // Position is continuous but the two derivatives can differ.
                Branch::Central => Some(v.scale(linscale / (1. - base.recip()) / h)),
                Branch::Negative => Some(v.divide(self.scale(-1.))?.scale(base.ln().recip())),
                Branch::Positive => Some(v.divide(self)?.scale(base.ln().recip())),
            },
            AxisScale::Function(_) => None,
        }
    }
}

fn convolution(a: Jet, b: Jet, indices: impl Iterator<Item = usize>, degree: usize) -> I {
    indices.fold(I::ZERO, |acc, k| acc.add(a.0[k].mul(b.0[degree - k])))
}
