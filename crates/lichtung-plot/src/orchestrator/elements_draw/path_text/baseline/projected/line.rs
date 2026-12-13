//! Remove parameter speed only when the source geometry proves it is safe.
//! Even tiny transverse control displacements can be magnified by a log axis.

use super::Source;
use crate::coordinates::Affine2D;
use crate::numeric::binary::{signed_ratio, units};
use crate::{Error, Result};
use kurbo::Point;
use num_bigint::{BigInt, Sign};

type Delta = [BigInt; 2];

fn delta(a: Point, b: Point) -> Result<Delta> {
    Ok([units(b.x)? - units(a.x)?, units(b.y)? - units(a.y)?])
}

// Test the original affine directions before endpoint projection or
// normalization can round away a turn (or manufacture one).
pub(in super::super) fn same_direction([a, b]: [Point; 2], [c, d]: [Point; 2]) -> Result<bool> {
    let [x, y] = delta(a, b)?;
    let [u, v] = delta(c, d)?;
    Ok(x.sign() == u.sign() && y.sign() == v.sign() && x * v == y * u)
}

// The input to each scale is affine in t. If either component is
// identically constant the other traverses a single interval monotonically.
// This test must precede scale evaluation, including for axis-mixing affines.
pub(in super::super) fn axial(a: Point, b: Point, before: Affine2D) -> Result<bool> {
    let [dx, dy] = delta(a, b)?;
    let [xx, yx, xy, yy, _, _] = before.coeffs();
    let constant =
        |x, y| -> Result<bool> { Ok((units(x)? * &dx + units(y)? * &dy).sign() == Sign::NoSign) };
    Ok(constant(xx, xy)? || constant(yx, yy)?)
}

// Convert a linear or quadratic derivative to quadratic Bernstein controls
// (up to a common factor). Exact binary determinants distinguish collinearity
// from a narrow curve even for coincident endpoints.
fn velocity(source: Source) -> Result<Option<[BigInt; 3]>> {
    let edges = match source {
        Source::Quad(q) => {
            let u = delta(q.p0, q.p1)?;
            let v = delta(q.p1, q.p2)?;
            let middle = std::array::from_fn(|i| &u[i] + &v[i]);
            [u.map(|x| x * 2), middle, v.map(|x| x * 2)]
        }
        Source::Cubic(c) => [delta(c.p0, c.p1)?, delta(c.p1, c.p2)?, delta(c.p2, c.p3)?],
        _ => return Ok(None),
    };
    let Some([dx, dy]) = edges
        .iter()
        .find(|[x, y]| x.sign() != Sign::NoSign || y.sign() != Sign::NoSign)
    else {
        return Ok(None);
    };
    if edges.iter().any(|[x, y]| x * dy != y * dx) {
        return Ok(None);
    }
    let vertical = dx.sign() == Sign::NoSign;
    Ok(Some(edges.map(|[x, y]| if vertical { y } else { x })))
}

// With s=t/(1-t), interior reversals are the positive simple roots of
// a + 2bs + cs². An exact zero discriminant is a pause, not a turn.
// Use the cancellation-free pair q/c, a/q; guard the integer square
// root with 64 fractional bits before conversion to binary64.
pub(super) fn turns(source: Source) -> Result<Option<[f64; 2]>> {
    let Some([a, b, c]) = velocity(source)? else {
        return Ok(None);
    };
    let mut cuts = [1.; 2];
    let disc = &b * &b - &a * &c;
    if disc.sign() == Sign::Plus {
        let negative = b.sign() != Sign::Minus;
        let q = (b.magnitude() << 64_usize) + (disc.magnitude() << 128_usize).sqrt();
        for (i, x) in [a, c].into_iter().enumerate() {
            if x.sign() == Sign::NoSign || (x.sign() == Sign::Minus) != negative {
                continue;
            }
            let scaled = x.magnitude() << 64_usize;
            let sum = &scaled + &q;
            let numerator = if i == 0 { scaled } else { q.clone() };
            let t = signed_ratio(numerator.into(), sum)?;
            if t <= 0. || t >= 1. {
                return Err(Error::Render(
                    "cannot resolve source reversal near a parameter endpoint".into(),
                ));
            }
            cuts[i] = t;
        }
        cuts.sort_by(f64::total_cmp);
    }
    Ok(Some(cuts))
}
