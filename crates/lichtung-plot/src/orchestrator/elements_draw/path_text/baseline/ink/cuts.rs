//! Reservations on the native operand. A site is ordered by trace and
//! parameter, never by its image. Keep the independently measured point
//! for the new endpoint, including at a non-dyadic panel crossing.
use super::super::{Curve, Source, ACCURACY};
use super::{push, Part, PathCommand, Piece, Run};
use crate::{Error, Result};
use kurbo::{BezPath, ParamCurve, ParamCurveArclen, Point};
use std::cmp::Ordering;

#[derive(Clone, Copy)]
pub(in super::super) struct Site {
    trace: usize,
    t: f64,
    point: Point,
}

impl Site {
    fn compare(self, b: Self) -> Ordering {
        self.trace
            .cmp(&b.trace)
            .then_with(|| self.t.total_cmp(&b.t))
    }
}

fn precision() -> Error {
    Error::Render("visible_only gap loses native paint parameter precision".into())
}

impl Run {
    fn mark(trace: usize, t: f64, point: Point) -> Result<Site> {
        if !(0. ..=1.).contains(&t) {
            return Err(precision());
        }
        // Canonicalize both copies of an internal knot.
        if t >= 1. {
            Ok(Site {
                trace: trace + 1,
                t: 0.,
                point,
            })
        } else {
            Ok(Site { trace, t, point })
        }
    }

    pub(in super::super) fn site(
        &self,
        parent: usize,
        part: &Part,
        s: f64,
        parameter: Option<f64>,
        domain: [f64; 2],
        distance: impl FnOnce() -> Result<f64>,
    ) -> Result<Site> {
        let first = self.pieces.partition_point(|p| p.parent < parent);
        let last = self.pieces.partition_point(|p| p.parent <= parent);
        let point = part.sample(s, false, false)?.0;
        if first == last {
            return Err(precision());
        }
        let p = &self.pieces[first];
        if last == first + 1 && p.straight()? {
            // An axial projection is monotone but not uniform in
            // source t. The order coordinate here is CSS fraction.
            return Self::mark(first, p.fraction(point)?, point);
        }
        if let Some(t) = parameter.filter(|_| !p.reparameterized) {
            for (i, native) in self.pieces[first..last].iter().enumerate() {
                let [lo, hi] = native.trace.cell.span.unwrap_or(domain);
                if lo <= t && t <= hi {
                    let u = if t >= hi { 1. } else { (t - lo) / (hi - lo) };
                    return Self::mark(first + i, u, point);
                }
            }
            return Err(precision());
        }
        // The original command was reduced to monotone lines. Its
        // reversals can split the two restrictions differently.
        let mut remaining = distance()?;
        for (i, p) in self.pieces[first..last].iter().enumerate() {
            crate::operation::check()?;
            let length = p.travel(1.)?;
            if remaining <= length || first + i + 1 == last {
                let u = if remaining >= length {
                    1.
                } else {
                    p.inverse(remaining, length)?
                };
                return Self::mark(first + i, u, point);
            }
            remaining -= length;
        }
        Err(precision())
    }

    fn bounds(&self) -> Result<(Site, Site)> {
        let n = self.pieces.len();
        Ok((
            Self::mark(0, 0., self.pieces[0].endpoint(0.)?)?,
            Self::mark(n - 1, 1., self.pieces[n - 1].endpoint(1.)?)?,
        ))
    }

    pub(in super::super) fn reserve(&mut self, a: Site, b: Site) -> Result<()> {
        match a.compare(b) {
            Ordering::Less => push(&mut self.cuts, (a, b)),
            Ordering::Greater if self.closed => {
                let (start, end) = self.bounds()?;
                if a.compare(end).is_lt() {
                    push(&mut self.cuts, (a, end))?;
                }
                if start.compare(b).is_lt() {
                    push(&mut self.cuts, (start, b))?;
                }
                Ok(())
            }
            _ => Err(precision()),
        }
    }

    pub(in super::super::super) fn merge(
        &mut self,
        part: Option<&Part>,
        holes: &[(f64, f64)],
    ) -> Result<()> {
        if let Some(part) = part {
            for &(a, b) in holes {
                crate::operation::check()?;
                self.reserve(self.locate(part, a)?, self.locate(part, b)?)?;
            }
        }
        self.cuts.sort_unstable_by(|a, b| a.0.compare(b.0));
        self.cuts.dedup_by(|next, prev| {
            if next.0.compare(prev.1).is_gt() {
                return false;
            }
            if next.1.compare(prev.1).is_gt() {
                prev.1 = next.1;
            }
            true
        });
        Ok(())
    }

    fn locate(&self, part: &Part, s: f64) -> Result<Site> {
        let i = self.pieces.partition_point(|p| p.stations.end < s);
        let p = &self.pieces[i];
        let local = s - p.stations.start;
        let t = if s <= p.stations.start {
            0.
        } else if s >= p.stations.end {
            1.
        } else if p.straight()? {
            local / (p.stations.end - p.stations.start)
        } else if matches!(part.edges[part.edge_at(s)].curve, Curve::Line(..)) {
            p.inverse(local, p.stations.end - p.stations.start)?
        } else {
            part.trace_parameter(s)?
        };
        Self::mark(i, t, part.sample(s, false, false)?.0)
    }

    // The line mesh is indexed by trace parameter, not by label
    // distance. Find the owning chord before rounding the paint vertices.
    fn chord(&self, site: Site) -> Result<(usize, f64)> {
        let Some(piece) = self.pieces.get(site.trace) else {
            return Ok((self.ink.end - 1, 0.));
        };
        if site.t == 0. {
            return Ok((piece.commands.start - 1, 0.));
        }
        let i = piece.knots.partition_point(|&t| t <= site.t);
        let lo = if i == 0 { 0. } else { piece.knots[i - 1] };
        let hi = piece.knots.get(i).copied().unwrap_or(1.);
        let fraction = (site.t - lo) / (hi - lo);
        if !(0. ..=1.).contains(&fraction) || i >= piece.commands.len() {
            return Err(precision());
        }
        Ok((piece.commands.start - 1 + i, fraction))
    }

    pub(in super::super::super) fn mesh_cuts(
        &self,
        part: Option<&Part>,
        holes: &[(f64, f64)],
        out: &mut Vec<std::ops::Range<(usize, f64)>>,
    ) -> Result<()> {
        // If a visible placement reserved this pen, merge() already
        // folded every full placement into the ordered site union.
        for &(a, b) in &self.cuts {
            crate::operation::check()?;
            push(out, self.chord(a)?..self.chord(b)?)?;
        }
        for &(a, b) in holes {
            crate::operation::check()?;
            let part = part.expect("full reservation");
            push(
                out,
                self.chord(self.locate(part, a)?)?..self.chord(self.locate(part, b)?)?,
            )?;
        }
        Ok(())
    }

    /// Scientific paths have one straight trace per nonempty edge.
    /// At a repeated vertex include all zero-length operands in the cut.
    pub(in super::super::super) fn line_cuts(
        &self,
        out: &mut Vec<std::ops::Range<(usize, f64)>>,
    ) -> Result<()> {
        for &(a, b) in &self.cuts {
            crate::operation::check()?;
            let start = if a.t == 0. {
                a.trace
                    .checked_sub(1)
                    .map_or(self.ink.start, |i| self.pieces[i].trace.command)
            } else {
                self.pieces[a.trace].trace.command - 1
            };
            let end = self
                .pieces
                .get(b.trace)
                .map_or(self.ink.end - 1, |p| p.trace.command - 1);
            push(out, (start, a.t)..(end, b.t))?;
        }
        Ok(())
    }

    pub(in super::super::super) fn reserved(&self) -> bool {
        !self.cuts.is_empty()
    }

    pub(in super::super::super) fn covered(&self) -> bool {
        matches!(&self.cuts[..],[(a,b)] if a.trace==0 && a.t==0. && b.trace==self.pieces.len())
    }

    pub(in super::super::super) fn dash_stations(&self) -> Result<(f64, Vec<(f64, f64)>)> {
        let mut stations = Vec::new();
        let mut length = 0.;
        for piece in &self.pieces {
            crate::operation::check()?;
            push(&mut stations, length)?;
            let end = length + piece.travel(1.)?;
            if end <= length || !end.is_finite() || end.next_up() - end > ACCURACY {
                return Err(precision());
            }
            length = end;
        }
        push(&mut stations, length)?;
        let station = |site: Site| -> Result<f64> {
            let start = stations[site.trace];
            if site.t == 0. {
                return Ok(start);
            }
            Ok(start + self.pieces[site.trace].travel(site.t)?)
        };
        let mut intervals = Vec::new();
        for &(a, b) in &self.cuts {
            crate::operation::check()?;
            let (lo, hi) = (station(a)?, station(b)?);
            if lo >= hi {
                return Err(precision());
            }
            push(&mut intervals, (lo, hi))?;
        }
        Ok((length, intervals))
    }

    pub(in super::super::super) fn visit_retained(
        &self,
        ink: &[PathCommand],
        mut visit: impl FnMut(&BezPath, [bool; 2]),
    ) -> Result<()> {
        let mut center = BezPath::new();
        let (start, end) = self.bounds()?;
        let mut cursor = if self.closed {
            self.cuts.last().expect("reserved").1
        } else {
            start
        };
        let tail = (!self.closed).then_some((end, end));
        for &(a, b) in self.cuts.iter().chain(&tail) {
            crate::operation::check()?;
            center.truncate(0);
            let path = &mut center;
            let mut moved = false;
            let mut append = |lo: Site, hi: Site| -> Result<()> {
                if !lo.compare(hi).is_lt() {
                    return Ok(());
                }
                if !moved {
                    path.move_to(lo.point);
                    moved = true;
                }
                let stop = hi.trace + usize::from(hi.t > 0.);
                for i in lo.trace..stop {
                    crate::operation::check()?;
                    let piece = &self.pieces[i];
                    let left = if i == lo.trace { lo.t } else { 0. };
                    let right = if i == hi.trace { hi.t } else { 1. };
                    let commands = &ink[piece.commands.clone()];
                    if left == 0. && right >= 1. {
                        piece.replay(commands, path)?;
                    } else {
                        let endpoint = if i + 1 == stop {
                            hi.point
                        } else {
                            piece.endpoint(1.)?
                        };
                        piece.append(commands, path, left, right, endpoint)?;
                    }
                }
                Ok(())
            };
            if self.closed && cursor.compare(a).is_gt() {
                append(cursor, end)?;
                append(start, a)?;
            } else {
                append(cursor, a)?;
            }
            if moved {
                visit(
                    &center,
                    [
                        !self.closed && cursor.compare(start).is_eq(),
                        !self.closed && a.compare(end).is_eq(),
                    ],
                );
            }
            cursor = b;
        }
        Ok(())
    }
}

impl Piece {
    // Original affine ink does not need a tangent or a certified
    // label station at a remote, unselected endpoint.
    pub(super) fn endpoint(&self, t: f64) -> Result<Point> {
        self.trace
            .map
            .point(self.trace.source.point(t).into())
            .map(Point::from)
    }

    fn straight(&self) -> Result<bool> {
        match self.trace.source {
            Source::Line(a, b) => Ok(self.trace.map.affine()
                || super::super::projected::axial(a, b, self.trace.map.before)?),
            _ => Ok(false),
        }
    }

    fn fraction(&self, p: Point) -> Result<f64> {
        let a = self.endpoint(0.)?;
        let b = self.endpoint(1.)?;
        let t = a.distance(p) / a.distance(b);
        if !t.is_finite() || (t > 1. && b.distance(p) > ACCURACY) {
            return Err(precision());
        }
        Ok(t.min(1.))
    }

    fn inverse(&self, distance: f64, length: f64) -> Result<f64> {
        if self.straight()? {
            return Ok(distance / length);
        }
        let mut lo = 0.;
        let mut hi = 1.;
        for _ in 0..64 {
            let mid = f64::midpoint(lo, hi);
            let diff = self.travel(mid)? - distance;
            if diff.abs() < ACCURACY {
                return Ok(mid);
            }
            if diff < 0. {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Err(precision())
    }

    fn travel(&self, t: f64) -> Result<f64> {
        if self.straight()? {
            return Ok(t * self.trace.point(0.)?.distance(self.trace.point(1.)?));
        }
        if self.trace.map.affine() {
            let map = |p: Point| self.trace.map.point(p.into()).map(Point::from);
            match self.trace.source {
                Source::Quad(q) => {
                    return Ok(kurbo::QuadBez::new(map(q.p0)?, map(q.p1)?, map(q.p2)?)
                        .subsegment(0. ..t)
                        .arclen(ACCURACY))
                }
                Source::Cubic(c) => {
                    return Ok(
                        kurbo::CubicBez::new(map(c.p0)?, map(c.p1)?, map(c.p2)?, map(c.p3)?)
                            .subsegment(0. ..t)
                            .arclen(ACCURACY),
                    )
                }
                _ => (),
            }
        }
        self.trace.travel(t)
    }

    pub(super) fn replay(&self, cmds: &[PathCommand], path: &mut BezPath) -> Result<()> {
        for &cmd in cmds {
            crate::operation::check()?;
            match cmd {
                PathCommand::LineTo(x, y) => path.line_to((x, y)),
                PathCommand::QuadTo(u, v, x, y) => path.quad_to((u, v), (x, y)),
                PathCommand::CubicTo(r, s, u, v, x, y) => path.curve_to((r, s), (u, v), (x, y)),
                PathCommand::Close => path.line_to(self.endpoint(1.)?),
                _ => unreachable!("native trace"),
            }
        }
        Ok(())
    }

    pub(super) fn append(
        &self,
        cmds: &[PathCommand],
        path: &mut BezPath,
        a: f64,
        b: f64,
        end: Point,
    ) -> Result<()> {
        match cmds[0] {
            PathCommand::QuadTo(u, v, x, y) => {
                let q = kurbo::QuadBez::new(self.trace.point(0.)?, (u, v).into(), (x, y).into())
                    .subsegment(a..b);
                path.quad_to(q.p1, end);
            }
            PathCommand::CubicTo(r, s, u, v, x, y)
                if matches!(self.trace.source, Source::Cubic(_)) =>
            {
                let c = kurbo::CubicBez::new(
                    self.trace.point(0.)?,
                    (r, s).into(),
                    (u, v).into(),
                    (x, y).into(),
                )
                .subsegment(a..b);
                path.curve_to(c.p1, c.p2, end);
            }
            PathCommand::CubicTo(..) => {
                // An affine arc's native cubics are paint, not its
                // parameterization. Restrict the continuous directed arc.
                let mut part = Part::default();
                self.trace.measure(&mut part)?;
                for edge in part.edges {
                    let domain = edge.curve.domain();
                    let width = domain.end - domain.start;
                    let lo = (a - domain.start).max(0.) / width;
                    let hi = (b.min(domain.end) - domain.start) / width;
                    if lo < hi {
                        edge.curve.append_offset(lo, hi, 0., path)?;
                    }
                }
            }
            _ => {
                let begin = self.knots.partition_point(|&t| t <= a);
                let finish = self.knots.partition_point(|&t| t < b);
                for &cmd in &cmds[begin..finish] {
                    crate::operation::check()?;
                    let PathCommand::LineTo(x, y) = cmd else {
                        unreachable!()
                    };
                    path.line_to((x, y));
                }
                path.line_to(end);
            }
        }
        Ok(())
    }
}

// Match each measured straight edge to its own drawing command. A
// repeated point has no measured edge but retains its command index.
impl Part {
    pub(in super::super::super) fn linear_cuts(
        &self,
        commands: &[PathCommand],
        base: usize,
        holes: &[(f64, f64)],
        out: &mut Vec<std::ops::Range<(usize, f64)>>,
    ) -> Result<()> {
        let mut vertices = Vec::new();
        let Some(PathCommand::MoveTo(x, y)) = commands.first() else {
            return Err(precision());
        };
        let first = (*x, *y);
        let mut prev = first;
        for (i, command) in commands[1..].iter().enumerate() {
            crate::operation::check()?;
            let next = match *command {
                PathCommand::LineTo(x, y) => (x, y),
                PathCommand::Close => first,
                _ => return Err(precision()),
            };
            if prev != next {
                push(&mut vertices, base + i)?;
            }
            prev = next;
        }
        if vertices.len() != self.edges.len() {
            return Err(precision());
        }
        let locate = |s: f64| -> Result<_> {
            if s <= 0. {
                return Ok((base, 0.));
            }
            if s >= self.length() {
                return Ok((base + commands.len() - 1, 0.));
            }
            let i = self.edge_at(s);
            let e = &self.edges[i];
            let t = e.parameter(s, self.offset)?;
            Ok(if t >= 1. {
                (vertices[i] + 1, 0.)
            } else {
                (vertices[i], t)
            })
        };
        for &(a, b) in holes {
            crate::operation::check()?;
            push(out, locate(a)?..locate(b)?)?;
        }
        Ok(())
    }
}
