//! Filled prose decorations. Cut the original primitives at stations on Q,
//! then trace both sides at the *same parameters*. The sides need not have
//! the same length, and neither is a sequence of rigid glyph rectangles.

use super::{left, regular, Curve, Mileage, Part, Station, ACCURACY};
use crate::layout::text::{path::PathFill, TextInkBounds, TextLinePlan};
use crate::{Color, Error, Result};
use kurbo::{Affine, BezPath, CubicBez, ParamCurve, PathEl, Vec2};

// Well below the line planner's 1/1024 CSS px coordinate quantum.
const TOLERANCE: f64 = 1e-6;

struct Span {
    after_run: usize,
    bounds: TextInkBounds,
    paint: Color,
}

pub(super) fn pen_rules(line: &TextLinePlan) -> Result<Vec<PathFill>> {
    use kurbo::Shape;
    crate::data::source::collect_source(spans(line)?.into_iter().map(|span| {
        Ok(PathFill {
            after_run: span.after_run,
            paint: span.paint,
            groups: None,
            extensions: None,
            path: span.bounds.rect().to_path(0.),
        })
    }))
}

fn spans(line: &TextLinePlan) -> Result<Vec<Span>> {
    let mut spans: Vec<Span> = Vec::new();
    crate::data::source::reserve_source(
        &mut spans,
        line.runs
            .iter()
            .map(|r| r.rules.iter().flatten().count())
            .sum(),
    )?;
    let mut previous = [None::<usize>; 2];
    for (i, run) in line.runs.iter().enumerate() {
        for (slot, &rule) in previous.iter_mut().zip(&run.rules) {
            let Some(bounds) = rule else {
                *slot = None;
                continue;
            };
            let paint = run.style.as_ref().expect("styled decoration").paint;
            // A font or bidi item boundary is not a new butt cap.
            if let Some(prev) = slot.map(|j| &mut spans[j]) {
                if prev.paint == paint
                    && prev.bounds.right == bounds.left
                    && prev.bounds.top == bounds.top
                    && prev.bounds.bottom == bounds.bottom
                {
                    prev.bounds.right = bounds.right;
                    prev.after_run = i;
                    continue;
                }
            }
            *slot = Some(spans.len());
            spans.push(Span {
                after_run: i,
                bounds,
                paint,
            });
        }
    }
    spans.sort_by_key(|span| span.after_run);
    Ok(spans)
}

impl Station<'_> {
    pub(in super::super) fn decorations(
        &self,
        line: &TextLinePlan,
        reverse: bool,
        rigid: bool,
        pivot: Vec2,
    ) -> Result<Vec<PathFill>> {
        if !line
            .runs
            .iter()
            .any(|r| r.rules.iter().any(Option::is_some))
            || (rigid && self.part.straight()?)
        {
            return Ok(Vec::new());
        }
        // x and y already include local pen shifts and the selected em.
        // y is positive above the pen (towards the reading-left normal).
        let sign = if reverse ^ self.flipped { -1. } else { 1. };
        crate::data::source::collect_source(spans(line)?.into_iter().map(|span| {
            #[expect(clippy::cast_precision_loss, reason = "selected CSS quanta")]
            let px = |v: i64| v as f64 / 1024.;
            let b = span.bounds;
            let (start, end) = self.occupied(px(b.left), px(b.right));
            let (first, last) = self.source_interval((start, end), reverse);
            let offsets = [b.top, b.bottom].map(|y| self.part.offset + sign * px(y));
            let mut extensions = None::<kurbo::Rect>;
            if let Some(ports) = self.ports {
                // Full page ink includes displaced rule portions outside Q.
                // Only their bounds are needed; never paint an extension.
                let (lo, hi) = self.pen_stations(px(b.left), px(b.right));
                let (head, tail) = ports.limits;
                for ((p, t), (a, z)) in ports.frames.into_iter().zip([
                    (lo.difference(head), hi.difference(head).min(0.)),
                    (lo.difference(tail).max(0.), hi.difference(tail)),
                ]) {
                    if a >= z {
                        continue;
                    }
                    for x in [a, z] {
                        for y in [px(b.top), px(b.bottom)] {
                            let q = p - pivot + t * x + left(t) * if self.flipped { -y } else { y };
                            if !q.is_finite() {
                                return Err(Error::Render(
                                    "non-finite pathtext rule extension".into(),
                                ));
                            }
                            extensions = Some(
                                extensions
                                    .map_or(kurbo::Rect::from_points(q, q), |r| r.union_pt(q)),
                            );
                        }
                    }
                }
            }
            let mut path = if self.ports.is_some() && start >= end {
                BezPath::new()
            } else {
                self.part
                    .band(first, last, offsets, self.ports.is_some())
                    .map_err(|e| {
                        e.with_prefix(&format!("pathtext decoration at {}..{}", start.0, end.0))
                    })?
            };
            path.apply_affine(Affine::translate(-pivot));
            if !path.is_finite() {
                return Err(Error::Render("non-finite pathtext decoration".into()));
            }
            Ok(PathFill {
                after_run: span.after_run,
                paint: span.paint,
                groups: None,
                path,
                extensions,
            })
        }))
    }
}

fn join_error() -> Error {
    Error::Render("continuous decoration requires a smooth pathtext join".into())
}

fn curvature_error() -> Error {
    Error::Render(
        "cannot establish regular decoration edges; reduce curvature, offset or thickness".into(),
    )
}

impl Part {
    fn band(
        &self,
        first: Mileage,
        end: Mileage,
        offsets: [f64; 2],
        clipped: bool,
    ) -> Result<BezPath> {
        let width = end.difference(first);
        if width <= 0.
            || width > self.length + ACCURACY
            || (!self.closed && (first.0 < -ACCURACY || end.0 > self.length + ACCURACY))
        {
            return Err(Error::Render(
                "displaced decoration exceeds its continuous part".into(),
            ));
        }
        let ranges = self.travel_ranges(first, end);
        let mut sides = [BezPath::new(), BezPath::new()];
        let mut last = None::<Vec2>;
        let mut initial = None;
        for (a, b) in ranges {
            if b <= a {
                continue;
            }
            self.visit_interval(a, b, |curve, t0, t1| {
                let (p, t) = curve.sample(t0)?;
                if last.is_some_and(|prev| (prev - t).hypot() > 1e-9) {
                    return Err(join_error());
                }
                initial.get_or_insert(t);
                for (side, d) in sides.iter_mut().zip(offsets) {
                    if last.is_none() {
                        side.move_to(p + left(t) * d);
                    }
                    curve.append_offset(t0, t1, d, side)?;
                }
                last = Some(curve.sample(t1)?.1);
                Ok(())
            })?;
        }
        let [mut outer, inner] = sides;
        // A full band rejoins across a smooth cut. At a clipped corner
        // the two normal caps instead belong to different one-sided frames.
        let smooth = initial
            .zip(last)
            .is_some_and(|(a, b)| (a - b).hypot() <= 1e-9);
        let closed = self.closed
            && if clipped {
                self.covers_turn(width) && smooth
            } else {
                (width - self.length).abs() <= ACCURACY
            };
        if closed {
            if !smooth {
                return Err(join_error());
            }
            outer.close_path();
        }
        for el in inner.reverse_subpaths() {
            match el {
                PathEl::MoveTo(p) if !closed => outer.line_to(p),
                _ => outer.push(el),
            }
        }
        outer.close_path();
        Ok(outer)
    }
}

impl Curve {
    pub(super) fn append_offset(&self, a: f64, b: f64, d: f64, path: &mut BezPath) -> Result<()> {
        match *self {
            Self::Projected(ref span) => span.append(a, b, d, path, TOLERANCE)?,
            Self::Line(..) => {
                let (p, t) = self.sample(b)?;
                path.line_to(p + left(t) * d);
            }
            Self::Circle {
                center,
                radial,
                sweep,
            } => {
                let radius = radial.hypot() + sweep.signum() * d;
                if radius <= 0. {
                    return Err(curvature_error());
                }
                let arc = kurbo::Arc::new(
                    center,
                    (radius, radius),
                    radial.angle() + a * sweep,
                    (b - a) * sweep,
                    0.,
                );
                for el in arc.append_iter(TOLERANCE / 2.) {
                    crate::operation::check()?;
                    path.push(el);
                }
            }
            Self::Bezier {
                cubic, quadratic, ..
            } => {
                let c = cubic.subsegment(a..b);
                if quadratic.is_some() && d == 0. {
                    // Undo degree elevation on the restricted polynomial.
                    path.quad_to(c.p0 + (c.p1 - c.p0) * 1.5, c.p3);
                } else {
                    append_cubic(c, d, path, 0)?;
                }
            }
        }
        Ok(())
    }
}

// Interpolate the unit normal at thirds. Certify it over the entire
// interval, not just at samples: the Bernstein coefficients bound both
// |n.n - 1| and |n.v| / |v|, where v is the quadratic velocity. A
// positive projection onto the chord lower-bounds |v|. By continuity and
// the exact initial normal these two bounds select the correct side.
fn normals(c: CubicBez, d: f64) -> Option<[Vec2; 4]> {
    let normal = |t| left(super::cubic_direction(c, t));
    let n0 = normal(0.);
    let n3 = normal(1.);
    let a = normal(1. / 3.) * 27. - n0 * 8. - n3;
    let b = normal(2. / 3.) * 27. - n0 - n3 * 8.;
    let n = [n0, (a * 2. - b) / 18., (b * 2. - a) / 18., n3];
    let v = [c.p1 - c.p0, c.p2 - c.p1, c.p3 - c.p2];
    let axis = (c.p3 - c.p0).normalize();
    let eps = (TOLERANCE / (3. * d.abs())).min(0.1);
    let mut length = [0.; 7];
    let mut dot = [0.; 6];
    let mut speed = [0.; 6];
    let weights = [1., 3., 3., 1.];
    for (i, ni) in n.iter().enumerate() {
        for (j, nj) in n.iter().enumerate() {
            length[i + j] += weights[i] * weights[j] * (ni.dot(*nj) - 1.);
        }
        for (j, vj) in v.iter().enumerate() {
            let w = weights[i] * [1., 2., 1.][j];
            dot[i + j] += w * ni.dot(*vj);
            speed[i + j] += w * axis.dot(*vj);
        }
    }
    let unit = length
        .into_iter()
        .zip([1., 6., 15., 20., 15., 6., 1.])
        .all(|(e, w)| e.abs() <= eps * w);
    let perpendicular = dot.into_iter().zip(speed).all(|(e, s)| e.abs() <= eps * s);
    (unit && perpendicular).then_some(n)
}

fn append_cubic(c: CubicBez, d: f64, path: &mut BezPath, depth: u8) -> Result<()> {
    crate::operation::check()?;
    if d == 0. {
        path.curve_to(c.p1, c.p2, c.p3);
        return Ok(());
    }
    if regular(c, d) {
        if let Some(n) = normals(c, d) {
            path.curve_to(c.p1 + n[1] * d, c.p2 + n[2] * d, c.p3 + n[3] * d);
            return Ok(());
        }
    }
    if depth >= 24 {
        return Err(curvature_error());
    }
    let (a, b) = c.subdivide();
    append_cubic(a, d, path, depth + 1)?;
    append_cubic(b, d, path, depth + 1)
}
