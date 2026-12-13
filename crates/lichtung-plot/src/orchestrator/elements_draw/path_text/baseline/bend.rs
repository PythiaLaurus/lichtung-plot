//! Freeze the selected visual pen on the measured offset guide.
//! All positions below are top-down CSS pixels relative to the command pivot.
mod bezier;
mod clip;
mod variable;

use super::{left, Curve, Edge, Mileage, Station, ACCURACY};
use crate::font::canonical::PreparedFontEnvironment;
use crate::layout::text::path::PathPlan;
use crate::render::primitives::CanonicalTextLine;
use crate::{Error, Result};
use clip::Clip;
use kurbo::{BezPath, CubicBez, ParamCurve, PathSeg, Point, Rect, Shape, Vec2};
use variable::{Guide, Variable};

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
        path.rigid = false;
        path.fills = super::decoration::pen_rules(line)?;
        let mut fills = CanonicalTextLine::pen_fills(index, line, &plan.style, path, fonts)?;
        let has_images = line.objects.iter().any(|o| !o.images.is_empty());
        let support = if has_images {
            // The preparatory ink proof can be inconclusive (for example
            // nested SVG clips). Use the resolved pen, never its viewport.
            let mut support = logical;
            let mut painted = None::<Rect>;
            for fill in &fills {
                crate::operation::check()?;
                let bounds = fill.path.bounding_box();
                support = support.union(bounds);
                if fill.paint.get_alpha() > 0. {
                    painted = Some(painted.map_or(bounds, |r| r.union(bounds)));
                }
            }
            path.bent_pen_ink = painted.map(pen_ink).transpose()?;
            support
        } else {
            line.ink_quanta.map_or(logical, |b| logical.union(b.rect()))
        };
        if support.width() == 0. {
            // A mandatory blank line only has its anchor frame.
            return Ok(false);
        }
        let map = Bend::new(self, reverse, pivot, support)?;
        for unit in &mut path.metrics.units {
            unit.bent_endpoints = Some([map.endpoint(unit.pen.0)?, map.endpoint(unit.pen.1)?]);
        }
        if let Some(clip) = &map.clip {
            for fill in &mut fills {
                crate::operation::check()?;
                (fill.path, fill.extensions) = clip.split(std::mem::take(&mut fill.path))?;
            }
        }
        if has_images {
            // A terminal cut can itself introduce a shared boundary.
            let mut paths = Vec::new();
            crate::data::source::reserve_source(&mut paths, fills.len())?;
            paths.extend(
                fills
                    .iter_mut()
                    .map(|f| &mut f.path)
                    .filter(|p| !p.is_empty()),
            );
            crate::render::region::align_paints(&mut paths)?;
        }
        for fill in &mut fills {
            crate::operation::check()?;
            fill.path = map.warp(&fill.path, true)?;
        }
        path.fills = fills;
        path.bent_logical = Some(map.logical(logical)?);
        Ok(true)
    }

    // Source position at pen x=0, and the range visiting the curve
    // when terminal ports prevent wrapping or extending overhang.
    fn bend_range(
        &self,
        reverse: bool,
        support: Rect,
    ) -> Result<(Mileage, Option<(Mileage, Mileage)>)> {
        if self.ports.is_some() {
            // Keep the origin on the same unwrapped axis as the window
            // even if the full pen starts many turns away.
            let (a, b) = self.source_interval(self.pen, reverse);
            let zero = if reverse ^ self.flipped { b } else { a };
            let occupied = self.occupied(support.x0, support.x1);
            return Ok((zero, Some(self.source_interval(occupied, reverse))));
        }
        if self.closed && (support.x0 < -self.length || support.x1 > 2. * self.length) {
            return Err(unsupported("ink extends beyond the neighbouring turns"));
        }
        let pen = if self.flipped { self.pen.1 } else { self.pen.0 };
        Ok((self.part.source_position(pen, reverse), None))
    }
}

fn pen_ink(bounds: Rect) -> Result<crate::layout::text::TextInkBounds> {
    use crate::layout::{kernel::ceil_spatial_quanta as ceil, text::TextInkBounds};
    Ok(TextInkBounds {
        left: -ceil(-bounds.x0)?,
        right: ceil(bounds.x1)?,
        top: ceil(-bounds.y0)?,
        bottom: -ceil(bounds.y1)?,
    })
}

struct Bend<'a> {
    spans: Vec<Span<'a>>,
    clip: Option<Clip>,
}

struct Span<'a> {
    start: f64,
    origin: Point,
    tangent: Vec2,
    // Signed curvature of Q in reading order, not of the source P.
    curvature: Curvature<'a>,
}

enum Curvature<'a> {
    Constant(f64),
    Variable(Variable<'a>),
}

impl<'a> Curvature<'a> {
    fn from_run(edges: &'a [Edge], offset: f64, sign: f64, pivot: Vec2) -> Self {
        let length = edges[edges.len() - 1].end - edges[0].start;
        let variable = |guide| Self::Variable(Variable::new(guide, length, offset, sign, pivot));
        match edges[0].curve {
            Curve::Circle { radial, sweep, .. } => {
                Self::Constant(sign * sweep.signum() / (radial.hypot() + offset * sweep.signum()))
            }
            Curve::Line(..) => Self::Constant(0.),
            Curve::Bezier { cubic, .. } => variable(Guide::Bezier(cubic)),
            Curve::Projected(_) => variable(Guide::Projected(edges)),
        }
    }
}

impl<'a> Bend<'a> {
    fn new(station: &Station<'a>, reverse: bool, pivot: Vec2, support: Rect) -> Result<Self> {
        let part = station.part;
        let back = reverse ^ station.flipped;
        let sign = if back { -1. } else { 1. };
        let clip = Clip::new(station, pivot)?;
        let (zero, window) = station.bend_range(reverse, support)?;

        let mut spans = Vec::new();
        let extend = clip.is_none() && !part.closed;
        // Include overhang across either side of the original MoveTo.
        let laps = if part.closed { -1..=2 } else { 0..=0 };
        let mut previous = None;
        for lap in laps {
            let shift = sign * f64::from(lap) * part.length;
            let origin = zero.shift(-shift);
            let x = |s| sign * Mileage::from(s).difference(origin);
            let (lo, hi) = if let Some((start, end)) = window {
                (start.shift(-shift), end.shift(-shift))
            } else if back {
                (origin.shift(-support.x1), origin.shift(-support.x0))
            } else {
                (origin.shift(support.x0), origin.shift(support.x1))
            };
            if lo >= hi {
                continue;
            }
            // Select the incident sides before rounding to pen coordinates.
            // Quadrature boundaries inside one trace are not ink knots.
            let start_index = part.edges.partition_point(|e| Mileage::from(e.end) <= lo);
            let end_index = part.edges.partition_point(|e| Mileage::from(e.start) < hi);
            let mut runs = part.edges[start_index..end_index].chunk_by(|a, b| {
                matches!((&a.curve, &b.curve),
                    (Curve::Projected(a), Curve::Projected(b)) if a.same_trace(b))
            });
            while let Some(edges) = if back { runs.next_back() } else { runs.next() } {
                crate::operation::check()?;
                let first = &edges[0];
                let last = &edges[edges.len() - 1];
                let (edge, exit, start, end) = if back {
                    (last, first, x(last.end), x(first.start))
                } else {
                    (first, last, x(first.start), x(last.end))
                };
                if let Some(before) = previous {
                    let (a, b): (&Curve, &Curve) = if back {
                        (&edge.curve, before)
                    } else {
                        (before, &edge.curve)
                    };
                    if !a.smooth_join(b, 32. * f64::EPSILON)? {
                        return Err(unsupported(&format!(
                            "no unique normal at a corner crossed at pen x={start}"
                        )));
                    }
                }
                previous = Some(&exit.curve);
                let (p, t) = edge.curve.sample(if back { 1. } else { 0. })?;
                let (origin, tangent) = part.frame(p, t, back)?;
                let span = Span {
                    start,
                    origin: origin - pivot,
                    tangent,
                    curvature: Curvature::from_run(edges, part.offset, sign, pivot),
                };
                spans
                    .try_reserve(3)
                    .map_err(|_| unsupported("span allocation failed"))?;
                if extend && spans.is_empty() && support.x0 < start {
                    spans.push(Span {
                        start: support.x0,
                        origin: span.origin + tangent * (support.x0 - start),
                        curvature: Curvature::Constant(0.),
                        tangent,
                    });
                }
                let terminal = if back {
                    first.start == 0.
                } else {
                    last.end >= part.length
                };
                let extension = (extend && terminal && support.x1 > end)
                    .then(|| span.point(Point::new(end, 0.)))
                    .transpose()?;
                spans.push(span);
                if let Some((origin, tangent, _)) = extension {
                    spans.push(Span {
                        start: end,
                        origin,
                        tangent,
                        curvature: Curvature::Constant(0.),
                    });
                }
            }
        }
        Ok(Self { spans, clip })
    }

    fn endpoint(&self, x: f64) -> Result<(f64, f64)> {
        let point = match self.clip.as_ref().and_then(|cut| cut.extension(x)) {
            Some(point) => point,
            None => self.at(x)?.point(Point::new(x, 0.))?.0,
        };
        Ok(point.into())
    }

    fn at(&self, x: f64) -> Result<&Span<'a>> {
        // A pen entirely beyond an open port can have no spans.
        let i = self.spans.partition_point(|s| s.start <= x);
        self.spans
            .get(i.saturating_sub(1))
            .ok_or_else(|| unsupported("unresolved travel interval"))
    }

    fn logical(&self, logical: Rect) -> Result<Rect> {
        let path = logical.to_path(0.);
        let (path, extra) = match &self.clip {
            Some(clip) => clip.split(path)?,
            None => (path, None),
        };
        let inside = self.warp(&path, false)?;
        Ok(match extra {
            Some(bounds) if inside.is_empty() => bounds,
            Some(bounds) => bounds.union(inside.bounding_box()),
            None => inside.bounding_box(),
        })
    }

    fn warp(&self, path: &BezPath, ink: bool) -> Result<BezPath> {
        let mut out = BezPath::new();
        for contour in path.subpaths() {
            crate::operation::checkpoint()?;
            let mut first = true;
            // Include the closing edge: a horizontal closing chord in
            // pen space generally maps to an arc, not a straight chord.
            for seg in kurbo::segments(contour.iter().copied()) {
                crate::operation::check()?;
                if first {
                    out.move_to(self.at(seg.start().x)?.point(seg.start())?.0);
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
        let first = self.spans.partition_point(|s| s.start <= bounds.x0);
        for span in self.spans[first..]
            .iter()
            .take_while(|s| s.start < bounds.x1)
        {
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
            let span = self.at(piece.eval(0.5).x)?;
            span.append(piece, ink, out, a..b, None)?;
            a = b;
        }
        Ok(())
    }
}

impl Span<'_> {
    fn point(&self, p: Point) -> Result<(Point, Vec2, f64)> {
        let u = p.x - self.start;
        let k = match &self.curvature {
            Curvature::Constant(k) => *k,
            Curvature::Variable(curve) => return curve.point(u, p.y),
        };
        let t = self.tangent;
        if k == 0. {
            return Ok((self.origin + t * u - left(t) * p.y, t, k));
        }
        let angle = u * k;
        let (s, c) = angle.sin_cos();
        let tangent = t * c - left(t) * s;
        // 1 - cos(angle) would lose the sag of a shallow arc.
        let q = self.origin + (t * s - left(t) * (2. * (angle * 0.5).sin().powi(2))) / k;
        Ok((q - left(tangent) * p.y, tangent, k))
    }

    fn append(
        &self,
        seg: PathSeg,
        ink: bool,
        out: &mut BezPath,
        interval: std::ops::Range<f64>,
        parent: Option<[f64; 4]>,
    ) -> Result<()> {
        crate::operation::check()?;
        let bounds = match &self.curvature {
            Curvature::Constant(0.) => {
                let map = |p: Point| {
                    self.origin + self.tangent * (p.x - self.start) - left(self.tangent) * p.y
                };
                match seg {
                    PathSeg::Line(l) => out.line_to(map(l.p1)),
                    PathSeg::Quad(q) => out.quad_to(map(q.p1), map(q.p2)),
                    PathSeg::Cubic(c) => out.curve_to(map(c.p1), map(c.p2), map(c.p3)),
                }
                return Ok(());
            }
            Curvature::Constant(k) => {
                let rect = seg.bounding_box();
                if ink && (k * rect.y0).max(k * rect.y1) >= 1_f64.next_down() {
                    return Err(unsupported(
                        "ink reaches the centre of curvature; the normal map folds",
                    ));
                }
                Some([k.abs(), 0., 0., 0.])
            }
            // A parent's regularity and derivative bounds also hold on
            // both halves. Re-invert only if a tighter bound can help.
            Curvature::Variable(curve) => match parent {
                Some(k) if fourth_bound(seg.to_cubic(), k) <= 384. * ACCURACY => parent,
                _ => curve.bounds(self.start, seg, ink)?,
            },
        };
        let c = match seg {
            PathSeg::Line(l) => CubicBez::new(
                l.p0,
                l.p0.lerp(l.p1, 1. / 3.),
                l.p0.lerp(l.p1, 2. / 3.),
                l.p1,
            ),
            _ => seg.to_cubic(),
        };
        if bounds.is_some_and(|k| fourth_bound(c, k) <= 384. * ACCURACY) {
            // dF = (1 - k y) T dx + N dy. Controls use one third of
            // the true derivative at each end, including glyph slope.
            let end = |p: Point, v: Vec2| -> Result<_> {
                let (q, t, k) = self.point(p)?;
                Ok((q, q + t * ((1. - k * p.y) * v.x) - left(t) * v.y))
            };
            let (_, a) = end(c.p0, c.p1 - c.p0)?;
            let (q, b) = end(c.p3, c.p2 - c.p3)?;
            out.curve_to(a, b, q);
            return Ok(());
        }
        // Require a distinguishable midpoint in either traversal of the
        // original pen segment, and actual progress in the rounded controls.
        let (lo, hi) = (interval.start, interval.end);
        let mid = lo.midpoint(hi);
        let (a, b) = c.subdivide();
        if !(lo < mid && mid < hi && 1. - hi < 1. - mid && 1. - mid < 1. - lo) || a == c || b == c {
            let rect = seg.bounding_box();
            return Err(unsupported(&format!(
                "cannot certify curvature regularity or outline precision at pen x={}..{}",
                rect.x0, rect.x1
            )));
        }
        self.append(PathSeg::Cubic(a), ink, out, lo..mid, bounds)?;
        self.append(PathSeg::Cubic(b), ink, out, mid..hi, bounds)
    }
}

// Cubic Hermite error <= sup |F''''| / 384 on the current unit interval.
// For F=Q(x)+yN(x), bound the pen derivatives by Bernstein differences.
fn fourth_bound(c: CubicBez, [k, dk, ddk, dddk]: [f64; 4]) -> f64 {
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
    let height = [c.p0, c.p1, c.p2, c.p3]
        .into_iter()
        .map(|p| p.y.abs())
        .fold(0., f64::max);
    // Magnitudes of the first four mileage derivatives of T (or N)
    // from T'=kN, N'=-kT. Only k is constant on a circular arc.
    let d2 = k * k + dk;
    let d3 = k.powi(3) + 3. * k * dk + ddk;
    let d4 = k.powi(4) + 6. * k * k * dk + 3. * dk * dk + 4. * k * ddk + dddk;
    let fourth = |a, b, c| a * x.powi(4) + 6. * b * x * x * xx + c * (3. * xx * xx + 4. * x * xxx);
    fourth(d3, d2, k)
        + height * fourth(d4, d3, d2)
        + 4. * y * (d3 * x.powi(3) + 3. * d2 * x * xx + k * xxx)
        + 6. * yy * (d2 * x * x + k * xx)
        + 4. * yyy * k * x
}
