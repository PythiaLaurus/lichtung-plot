//! Equal ordering parameters are not evidence of a common crossing.
//! Reconstruct the two exact equations only when the removed strips meet.

use super::{contact, power, repeated, unresolved, Axis, Cut, Equation, Source};
use crate::numeric::binary::units;
use crate::Result;
use num_bigint::{BigInt, Sign};
use std::cmp::Ordering;

impl Cut {
    pub(in super::super) fn compare(
        self,
        other: Self,
        source: Source,
        axes: &[Axis],
    ) -> Result<Ordering> {
        let (Some((i, x)), Some((j, y))) = (self.edge, other.edge) else {
            return Ok(self.t.total_cmp(&other.t));
        };
        // Distinct nearest-even polynomial results have a strict order,
        // even when there is no representable parameter between them.
        if (self.t - other.t).abs() > self.radius + other.radius
            || self.t <= 0. && other.t <= 0.
            || self.t >= 1. && other.t >= 1.
        {
            return Ok(self.t.total_cmp(&other.t));
        }
        // A bracket is not an exact input level. A common factor at one
        // end would not prove that the actual viewport crossing coincides.
        if self.bracketed || other.bracketed {
            return Err(
                unresolved().with_prefix(&format!("viewport inverse at t={}..{}", self.t, other.t))
            );
        }
        let first = axes[i].equation(source, x)?;
        let last = axes[j].equation(source, y)?;
        let shared = match (first, last) {
            (Equation::Line(a, b), Equation::Line(c, d)) => a * d == b * c,
            (Equation::Bezier(a), Equation::Bezier(b)) => {
                common_root(factor(&a, self.contact), factor(&b, other.contact), self.t)?
            }
            (Equation::Arc(a), Equation::Arc(b)) => common_ray(&a, &b, self.ray, other.ray),
            _ => unreachable!("one source primitive"),
        };
        if !shared {
            return Err(unresolved().with_prefix(&format!("t={}..{}", self.t, other.t)));
        }
        Ok(Ordering::Equal)
    }
}

// Reduce to the requested multiplicity so a contact elsewhere cannot
// stand in for this crossing (or vice versa).
type Polynomial = [BigInt; 4];

fn factor(controls: &Polynomial, even: bool) -> Polynomial {
    match if even {
        contact(controls)
    } else {
        repeated(controls)
    } {
        Some((n, d)) => [-n, d, BigInt::default(), BigInt::default()],
        None => power(controls),
    }
}

fn degree(p: &Polynomial) -> Option<usize> {
    p.iter().rposition(|v| v.sign() != Sign::NoSign)
}

// Euclid by integer pseudo-remainders. Multiplying by the divisor's
// leading coefficient before subtraction keeps every step exact.
fn gcd(mut a: Polynomial, mut b: Polynomial) -> Polynomial {
    while let Some(j) = degree(&b) {
        while let Some(i) = degree(&a).filter(|i| *i >= j) {
            let lead = a[i].clone();
            for k in 0..=i {
                a[k] *= &b[j];
                if k >= i - j {
                    a[k] -= &lead * &b[k - (i - j)];
                }
            }
        }
        std::mem::swap(&mut a, &mut b);
    }
    a
}

fn common_root(a: Polynomial, b: Polynomial, t: f64) -> Result<bool> {
    let factor = gcd(a, b);
    let Some(n) = degree(&factor).filter(|n| *n > 0) else {
        return Ok(false);
    };
    // Cell edges are integer multiples of 2^-1075. Each strip has
    // already proved at most one crossing per cell. A sign change of
    // the common factor must therefore be that very crossing.
    let center = units(t)?;
    let sign = |neighbor: f64| -> Result<Sign> {
        let x = &center + units(neighbor)?;
        let mut v = factor[n].clone();
        for k in (0..n).rev() {
            v = v * &x + (&factor[k] << ((n - k) * 1075));
        }
        Ok(v.sign())
    };
    let lo = sign(t.next_down())?;
    let hi = sign(t.next_up())?;
    Ok(if lo == Sign::NoSign || hi == Sign::NoSign {
        t.to_bits().is_multiple_of(2)
    } else {
        lo != hi
    })
}

// Intersect both edge equations in (cos θ, sin θ). The oriented
// determinants select which of the two crossing rays each cut represents.
fn common_ray([a, b, c]: &[BigInt; 3], [d, e, f]: &[BigInt; 3], first: Sign, last: Sign) -> bool {
    let det = a * e - b * d;
    let x = b * f - c * e;
    let y = c * d - a * f;
    if det.sign() == Sign::NoSign {
        return x.sign() == Sign::NoSign
            && y.sign() == Sign::NoSign
            && first == (a * d + b * e).sign() * last;
    }
    &x * &x + &y * &y == &det * &det
        && (a * &y - b * &x).sign() == det.sign() * first
        && (d * &y - e * &x).sign() == det.sign() * last
}
