//! Freeze the selected visual pen on piecewise constant-curvature travel.
//! All positions below are top-down CSS pixels relative to the command pivot.
use super::{left, Curve, Mileage, Station, ACCURACY};
use crate::font::canonical::PreparedFontEnvironment;
use crate::layout::text::path::{PathFill, PathPlan};
use crate::render::primitives::CanonicalTextLine;
use crate::{Error, Result};
use kurbo::{BezPath, CubicBez, ParamCurve, PathSeg, Point, Rect, Shape, Vec2};

fn unsupported(reason: &str) -> Error {
    Error::Render(format!("pathtext bend=true: {reason}").into())
}

impl Station<'_> {
    // A genuinely straight pen already has the exact affine map. Keep
    // ordinary placement rounding and selectable replay in that case.
    pub(in super::super) fn bend(
        &self,
        path: &mut PathPlan,
        plan: &crate::layout::ResolvedTextPlan,
        index: usize,
        fonts: &PreparedFontEnvironment,
        reverse: bool,
        pivot: Vec2,
    ) -> Result<bool> {
        let line = &plan.lines[index];
        if self.ports.is_some() {
            return Err(unsupported("terminal overflow Clip is unsupported"));
        }
        if line.objects.iter().any(|o| !o.images.is_empty()) {
            return Err(unsupported(
                "external FormulaBox graphics have no bendable outline",
            ));
        }
        for edge in &self.part.edges {
            crate::operation::check()?;
            if !matches!(
                edge.curve,
                Curve::Line(_, _, Some(_)) | Curve::Circle { .. }
            ) {
                return Err(unsupported(
                    "requires native straight lines or circle-preserving arcs",
                ));
            }
        }
        if self.part.straight()? {
            return Ok(false);
        }

        #[expect(clippy::cast_precision_loss, reason = "selected line in CSS quanta")]
        let px = |v: i64| v as f64 / 1024.;
        let logical = Rect::new(
            0.,
            -px(plan.first_baseline_quanta.unwrap_or(0)),
            px(line.logical_advance_quanta),
            px(plan.height_quanta - plan.last_baseline_quanta.unwrap_or(0)),
        );
        let support = line.ink_quanta.map_or(logical, |b| logical.union(b.rect()));
        if support.width() == 0. {
            // A mandatory blank line only has its anchor frame.
            return Ok(false);
        }
        let map = Bend::new(self, reverse, pivot, support)?;
        path.rigid = false;
        for unit in &mut path.metrics.units {
            unit.bent_endpoints = Some([unit.pen.0, unit.pen.1].map(|x| {
                let p = map.at(x).point(Point::new(x, 0.)).0;
                (p.x, p.y)
            }));
        }
        // Feed the ordinary path paint walk coalesced prose rules in pen
        // space. It interleaves them with glyphs and math rules exactly once.
        path.fills = super::decoration::pen_rules(line)?;
        let mut fills = Vec::new();
        CanonicalTextLine::visit_pen_fills(line, &plan.style, path, fonts, |ink, paint| {
            let ink = crate::render::ink::geometry::close_for_fill(ink);
            if !ink.is_empty() {
                fills
                    .try_reserve(1)
                    .map_err(|_| unsupported("fill allocation failed"))?;
                fills.push(PathFill {
                    after_run: 0,
                    paint,
                    extensions: None,
                    path: map.warp(&ink, true)?,
                });
            }
            Ok(())
        })?;
        path.fills = fills;
        path.bent_logical = Some(map.warp(&logical.to_path(0.), false)?.bounding_box());
        Ok(true)
    }
}

struct Bend(Vec<Span>);

#[derive(Clone, Copy)]
struct Span {
    start: f64,
    origin: Point,
    tangent: Vec2,
    // Signed curvature of Q in reading order, not of the source P.
    k: f64,
}

impl Bend {
    fn new(station: &Station<'_>, reverse: bool, pivot: Vec2, support: Rect) -> Result<Self> {
        let part = station.part;
        let back = reverse ^ station.flipped;
        let sign = if back { -1. } else { 1. };
        let pen = if station.flipped {
            station.pen.1
        } else {
            station.pen.0
        };
        let zero = part.source_position(pen, reverse);

        let mut spans = Vec::new();
        // Include overhang across either side of the original MoveTo.
        let laps = if part.closed { -1..=2 } else { 0..=0 };
        if part.closed && (support.x0 < -part.length || support.x1 > 2. * part.length) {
            return Err(unsupported("ink extends beyond the neighbouring turns"));
        }
        let mut previous = None;
        for lap in laps {
            let shift = sign * f64::from(lap) * part.length;
            let origin = zero.shift(-shift);
            let x = |s| sign * Mileage::from(s).difference(origin);
            let (lo, hi) = if back {
                (origin.shift(-support.x1), origin.shift(-support.x0))
            } else {
                (origin.shift(support.x0), origin.shift(support.x1))
            };
            for i in 0..part.edges.len() {
                crate::operation::check()?;
                let edge = &part.edges[if back { part.edges.len() - 1 - i } else { i }];
                // Take only the incident side at a terminal knot. Compare
                // the full station before rounding to pen coordinates.
                if Mileage::from(edge.end) <= lo || Mileage::from(edge.start) >= hi {
                    continue;
                }
                let (start, end) = if back {
                    (x(edge.end), x(edge.start))
                } else {
                    (x(edge.start), x(edge.end))
                };
                if let Some(before) = previous {
                    let (a, b): (&Curve, &Curve) = if back {
                        (&edge.curve, before)
                    } else {
                        (before, &edge.curve)
                    };
                    if !a.smooth_join(b, 32. * f64::EPSILON)? {
                        return Err(unsupported(
                            "no unique normal at a corner crossed by the pen or ink",
                        ));
                    }
                }
                previous = Some(&edge.curve);
                let (p, t) = edge.curve.sample(if back { 1. } else { 0. })?;
                let (origin, tangent) = part.frame(p, t, back)?;
                let k = match edge.curve {
                    Curve::Circle { radial, sweep, .. } => {
                        sign * sweep.signum() / (radial.hypot() + part.offset * sweep.signum())
                    }
                    _ => 0.,
                };
                let span = Span {
                    start,
                    origin: origin - pivot,
                    tangent,
                    k,
                };
                spans
                    .try_reserve(3)
                    .map_err(|_| unsupported("span allocation failed"))?;
                if !part.closed && i == 0 && support.x0 < start {
                    spans.push(Span {
                        start: support.x0,
                        origin: span.origin + tangent * (support.x0 - start),
                        k: 0.,
                        tangent,
                    });
                }
                spans.push(span);
                if !part.closed && i + 1 == part.edges.len() && support.x1 > end {
                    let (origin, tangent) = span.point(Point::new(end, 0.));
                    spans.push(Span {
                        start: end,
                        origin,
                        tangent,
                        k: 0.,
                    });
                }
            }
        }
        if spans.is_empty() {
            return Err(unsupported("unresolved travel interval"));
        }
        Ok(Self(spans))
    }

    fn at(&self, x: f64) -> Span {
        self.0[self.0.partition_point(|s| s.start <= x).saturating_sub(1)]
    }

    fn warp(&self, path: &BezPath, ink: bool) -> Result<BezPath> {
        let mut out = BezPath::new();
        for contour in path.subpaths() {
            let mut first = true;
            // Include the closing edge: a horizontal closing chord in
            // pen space generally maps to an arc, not a straight chord.
            for seg in kurbo::segments(contour.iter().copied()) {
                crate::operation::check()?;
                if first {
                    out.move_to(self.at(seg.start().x).point(seg.start()).0);
                    first = false;
                }
                self.append(seg, ink, &mut out)?;
            }
            if !first {
                out.close_path();
            }
        }
        if !out.is_finite() {
            return Err(unsupported("non-finite bent geometry"));
        }
        Ok(out)
    }

    fn append(&self, seg: PathSeg, ink: bool, out: &mut BezPath) -> Result<()> {
        let bounds = seg.bounding_box();
        let mut cuts = Vec::new();
        let first = self.0.partition_point(|s| s.start <= bounds.x0);
        for span in self.0[first..].iter().take_while(|s| s.start < bounds.x1) {
            crate::operation::check()?;
            let x = span.start;
            cuts.try_reserve(3)
                .map_err(|_| unsupported("segment cut allocation failed"))?;
            match seg {
                PathSeg::Line(l) => cuts.push((x - l.p0.x) / (l.p1.x - l.p0.x)),
                PathSeg::Quad(q) => cuts.extend(kurbo::common::solve_quadratic(
                    q.p0.x - x,
                    2. * (q.p1.x - q.p0.x),
                    q.p0.x - 2. * q.p1.x + q.p2.x,
                )),
                PathSeg::Cubic(c) => {
                    let [a, b, d] = [c.p1.x - c.p0.x, c.p2.x - c.p1.x, c.p3.x - c.p2.x];
                    cuts.extend(kurbo::common::solve_cubic(
                        c.p0.x - x,
                        3. * a,
                        3. * (b - a),
                        d - 2. * b + a,
                    ));
                }
            }
        }
        cuts.sort_unstable_by(f64::total_cmp);
        let mut a = 0.;
        for b in cuts.into_iter().filter(|&t| t > 0. && t < 1.).chain([1.]) {
            if b <= a {
                continue;
            }
            let piece = seg.subsegment(a..b);
            let span = self.at(piece.eval(0.5).x);
            if ink && span.k != 0. {
                let rect = piece.bounding_box();
                if (span.k * rect.y0).max(span.k * rect.y1) >= 1_f64.next_down() {
                    return Err(unsupported(
                        "ink reaches the centre of curvature; the normal map folds",
                    ));
                }
            }
            span.append(piece, out, 0)?;
            a = b;
        }
        Ok(())
    }
}

impl Span {
    fn point(self, p: Point) -> (Point, Vec2) {
        let u = p.x - self.start;
        let t = self.tangent;
        if self.k == 0. {
            return (self.origin + t * u - left(t) * p.y, t);
        }
        let angle = u * self.k;
        let (s, c) = angle.sin_cos();
        let tangent = t * c - left(t) * s;
        // 1 - cos(angle) would lose the sag of a shallow arc.
        let q = self.origin + (t * s - left(t) * (2. * (angle * 0.5).sin().powi(2))) / self.k;
        (q - left(tangent) * p.y, tangent)
    }

    fn append(self, seg: PathSeg, out: &mut BezPath, depth: u8) -> Result<()> {
        crate::operation::check()?;
        if self.k == 0. {
            let map = |p| self.point(p).0;
            match seg {
                PathSeg::Line(l) => out.line_to(map(l.p1)),
                PathSeg::Quad(q) => out.quad_to(map(q.p1), map(q.p2)),
                PathSeg::Cubic(c) => out.curve_to(map(c.p1), map(c.p2), map(c.p3)),
            }
            return Ok(());
        }
        let c = match seg {
            PathSeg::Line(l) => CubicBez::new(
                l.p0,
                l.p0.lerp(l.p1, 1. / 3.),
                l.p0.lerp(l.p1, 2. / 3.),
                l.p1,
            ),
            _ => seg.to_cubic(),
        };
        if fourth_bound(c, self.k.abs()) <= 384. * ACCURACY {
            // dF = (1 - k y) T dx + N dy. Controls use one third of
            // the true derivative at each end, including glyph slope.
            let end = |p: Point, v: Vec2| {
                let (q, t) = self.point(p);
                (q, q + t * ((1. - self.k * p.y) * v.x) - left(t) * v.y)
            };
            let (_, a) = end(c.p0, c.p1 - c.p0);
            let (q, b) = end(c.p3, c.p2 - c.p3);
            out.curve_to(a, b, q);
            return Ok(());
        }
        if depth >= 24 {
            return Err(unsupported("cannot certify bent outline precision"));
        }
        let (a, b) = c.subdivide();
        self.append(PathSeg::Cubic(a), out, depth + 1)?;
        self.append(PathSeg::Cubic(b), out, depth + 1)
    }
}

// Cubic Hermite error <= sup |F''''| / 384 on the current unit interval.
// Bound x', x'', x''' (and y) by Bernstein control differences. At fixed
// y, |∂x^j F| = |1-ky| |k|^(j-1); each derivative of the normal costs |k|.
fn fourth_bound(c: CubicBez, k: f64) -> f64 {
    let [a, b, d] = [c.p1 - c.p0, c.p2 - c.p1, c.p3 - c.p2];
    let bounds = |a: f64, b: f64, d: f64| {
        [
            3. * a.abs().max(b.abs()).max(d.abs()),
            6. * (b - a).abs().max((d - b).abs()),
            6. * (d - 2. * b + a).abs(),
        ]
    };
    let [x, xx, xxx] = bounds(a.x, b.x, d.x);
    let [y, yy, yyy] = bounds(a.y, b.y, d.y);
    let radius = 1.
        + k * [c.p0, c.p1, c.p2, c.p3]
            .into_iter()
            .map(|p| p.y.abs())
            .fold(0., f64::max);
    let w = k * x;
    radius * (w.powi(3) * x + 6. * w * w * xx + k * (3. * xx * xx + 4. * x * xxx))
        + 4. * y * (w.powi(3) + 3. * w * k * xx + k * xxx)
        + 6. * yy * (w * w + k * xx)
        + 4. * yyy * w
}
