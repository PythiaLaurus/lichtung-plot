//! Axis events of the retained Béziers. Winding needs signed crossings;
//! clip partitioning also needs contacts that do not change the winding.

use crate::style::FillRule;
use kurbo::{BezPath, PathSeg, Point};

pub(crate) fn contains(path: &BezPath, rule: FillRule, point: Point) -> bool {
    let count = winding(path, point);
    match rule {
        FillRule::NonZero => count != 0,
        FillRule::EvenOdd => count % 2 != 0,
    }
}

/// Cast to the left, owning the smaller y of each traversal, never the
/// larger one. Paths have already been closed under the caller's fill policy.
pub(crate) fn winding(path: &BezPath, point: Point) -> i32 {
    path.segments()
        .map(|segment| match segment {
            PathSeg::Line(line) => line_crossing(line.p0, line.p1, point),
            PathSeg::Quad(q) => curve_crossings([q.p0, q.p1, q.p2], point),
            PathSeg::Cubic(c) => curve_crossings([c.p0, c.p1, c.p2, c.p3], point),
        })
        .sum()
}

fn line_crossing(start: Point, end: Point, point: Point) -> i32 {
    let sign = i32::from(start.y > point.y) - i32::from(end.y > point.y);
    if sign == 0 || point.x < start.x.min(end.x) {
        return 0;
    }
    if point.x >= start.x.max(end.x) {
        return sign;
    }
    // Compare the intersection with the ray origin in local coordinates.
    let a = start - point;
    let b = end - point;
    if a.cross(b) * f64::from(sign) >= 0. {
        sign
    } else {
        0
    }
}

fn curve_crossings<const N: usize>(controls: [Point; N], point: Point) -> i32 {
    if controls.iter().all(|p| p.y > point.y)
        || controls.iter().all(|p| p.y <= point.y)
        || controls.iter().all(|p| p.x > point.x)
    {
        return 0;
    }
    // Entire hull on the ray side: internal up/down crossings telescope.
    if controls.iter().all(|p| p.x <= point.x) {
        return i32::from(controls[0].y > point.y) - i32::from(controls[N - 1].y > point.y);
    }
    let x = controls.map(|p| p.x - point.x);
    events(controls.map(|p| p.y - point.y))
        .into_iter()
        .flatten()
        .filter_map(|(t, sign)| (sign != 0 && eval(x, t) <= 0.).then_some(sign))
        .sum()
}

pub(super) fn roots(seg: PathSeg, axis: usize, value: f64) -> impl Iterator<Item = f64> {
    residual_roots(
        seg,
        move |p| if axis == 0 { p.x - value } else { p.y - value },
    )
}

pub(super) fn residual_roots(
    seg: PathSeg,
    delta: impl Fn(Point) -> f64,
) -> impl Iterator<Item = f64> {
    match seg {
        PathSeg::Line(l) => {
            let start = delta(l.p0);
            let end = delta(l.p1);
            let t = start / (start - end);
            [((0. ..=1.).contains(&t)).then_some((t, 0)), None, None]
        }
        PathSeg::Quad(q) => events([q.p0, q.p1, q.p2].map(delta)),
        PathSeg::Cubic(c) => events([c.p0, c.p1, c.p2, c.p3].map(delta)),
    }
    .into_iter()
    .flatten()
    .map(|(t, _)| t)
}

// de Casteljau on residuals from the scan line. In particular, never
// normalize a cubic by a leading coefficient formed by cancellation.
fn eval<const N: usize>(mut values: [f64; N], t: f64) -> f64 {
    for width in (1..N).rev() {
        for i in 0..width {
            values[i] = (1. - t) * values[i] + t * values[i + 1];
        }
    }
    values[0]
}

fn events<const N: usize>(v: [f64; N]) -> [Option<(f64, i32)>; 3] {
    let mut hits = [None; 3];
    if v.iter().all(|&y| y > 0.) || v.iter().all(|&y| y < 0.) {
        return hits;
    }
    // Derivative control values (apart from the common degree factor).
    // Only derivative roots divide the domain. Each resulting monotone
    // interval brackets at most one crossing of the original polynomial.
    let first = v[1] - v[0];
    let second = v[2] - v[1];
    let extrema = if N == 3 {
        kurbo::common::solve_quadratic(first, second - first, 0.)
    } else {
        let third = v[3] - v[2];
        kurbo::common::solve_quadratic(
            first,
            2. * (second - first),
            (third - second) - (second - first),
        )
    };
    let mut lo = 0.;
    let mut start = v[0];
    for (slot, hi) in hits.iter_mut().zip(
        extrema
            .into_iter()
            .filter(|&t| t > 0. && t < 1.)
            .chain([1.]),
    ) {
        let end = if hi < 1. { eval(v, hi) } else { v[N - 1] };
        let sign = i32::from(start > 0.) - i32::from(end > 0.);
        // Use the identical knot for both neighbours. At a minimum the
        // two contributions cancel, at a maximum neither owns the point.
        let t = if start == 0. {
            Some(lo)
        } else if end == 0. {
            Some(hi)
        } else if sign != 0 {
            let direction = -f64::from(sign);
            // ITP expects increasing signs. Its stopping width is in
            // unit parameter space, not a threshold on geometry or degree.
            Some(kurbo::common::solve_itp(
                |t| direction * eval(v, t),
                lo,
                hi,
                f64::EPSILON * 0.5,
                1,
                0.2 / (hi - lo),
                direction * start,
                direction * end,
            ))
        } else {
            None
        };
        *slot = t.map(|t| (t, sign));
        lo = hi;
        start = end;
    }
    hits
}

#[test]
fn a_small_cubic_touches_then_crosses_and_returns_through_a_vertex() {
    // y = 3s (2t-1)^2 (3-4t). Scaling the ordinate must not demote
    // this cubic. The double root contributes zero and the vertex once.
    let s = 2_f64.powi(-60);
    let mut path = BezPath::new();
    path.move_to((0., 9. * s));
    path.curve_to((1., -7. * s), (2., 5. * s), (3., -3. * s));
    path.line_to((4., 0.));
    path.line_to((5., 9. * s));
    path.close_path();
    let reverse = path.reverse_subpaths();
    for (x, signed) in [(2., 0), (2.5, 1), (4.5, 0)] {
        let probe = Point::new(x, 0.);
        assert_eq!(winding(&path, probe), signed);
        assert_eq!(winding(&reverse, probe), -signed);
    }
}
