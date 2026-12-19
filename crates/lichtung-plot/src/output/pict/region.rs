//! QuickDraw regions are ordered horizontal spans. Intersect clip paths in
//! this representation and emit the symmetric difference at each change of
//! scanline. Compound glyphs and strokes retain their winding and holes.
use super::{failure, Bounds, Picture};
use crate::{operation, style::FillRule, Result};
use kurbo::{BezPath, PathEl, Point, Shape};

#[derive(Clone, Debug)]
pub(super) struct Region {
    pub bounds: Bounds,
    // Rectangles need no inversion points.
    rows: Vec<Vec<u16>>,
}

pub(super) fn grid(x: f64) -> u16 {
    // Pixel centres on a left/top edge belong to the shape.
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    {
        (x - 0.5).ceil().clamp(0., 32767.) as u16
    }
}

impl Region {
    pub(super) fn rect(bounds: Bounds) -> Self {
        Self {
            bounds,
            rows: Vec::new(),
        }
    }
    pub(super) fn empty(&self) -> bool {
        self.bounds[0] >= self.bounds[2] || self.bounds[1] >= self.bounds[3]
    }
    pub(super) fn rectangular(&self) -> bool {
        self.rows.is_empty()
    }
    fn row(&self, y: u16) -> &[u16] {
        debug_assert!(!self.rectangular());
        &self.rows[usize::from(y - self.bounds[0])]
    }

    pub(super) fn shape(&self, path: &BezPath, rule: FillRule) -> Result<Self> {
        if self.empty() || path.is_empty() {
            return Ok(Self::rect([0; 4]));
        }
        if !path.is_finite() {
            return Err(failure("non-finite QuickDraw geometry"));
        }
        let extents = path.bounding_box();
        let [clip_top, clip_left, bottom, clip_right] = self.bounds;
        let (top, left, end, right) = (
            grid(extents.y0).max(clip_top),
            grid(extents.x0).max(clip_left),
            grid(extents.y1).min(bottom),
            grid(extents.x1).min(clip_right),
        );
        if top >= end || left >= right {
            return Ok(Self::rect([0; 4]));
        }
        let mut edges = vec![Vec::new(); usize::from(end - top)];
        let mut prev = Point::ZERO;
        let mut first = Point::ZERO;
        let closed = crate::render::ink::geometry::close_for_fill(path);
        kurbo::flatten(closed.iter(), 0.1, |el| {
            let next = match el {
                PathEl::MoveTo(p) => {
                    first = p;
                    prev = p;
                    return;
                }
                PathEl::LineTo(p) => p,
                PathEl::ClosePath => first,
                _ => unreachable!("flattened path"),
            };
            let (a, b, sign) = if prev.y < next.y {
                (prev, next, 1)
            } else {
                (next, prev, -1)
            };
            for y in grid(a.y).max(top)..grid(b.y).min(end) {
                let ratio = (f64::from(y) + 0.5 - a.y) / (b.y - a.y);
                let x = grid((b.x - a.x).mul_add(ratio, a.x)).clamp(left, right);
                edges[usize::from(y - top)].push((x, sign));
            }
            prev = next;
        });
        let mut rows = Vec::with_capacity(edges.len());
        let mut bounds = [end, right, top, left];
        for (y, mut line) in (top..end).zip(edges) {
            operation::check()?;
            line.sort_unstable();
            let mut spans = Vec::new();
            let mut winding = 0_i64;
            for (x, sign) in line {
                let before = winding;
                winding += sign;
                if rule == FillRule::EvenOdd || (before == 0) != (winding == 0) {
                    if spans.last() == Some(&x) {
                        spans.pop();
                    } else {
                        spans.push(x);
                    }
                }
            }
            if !self.rectangular() {
                spans = intersect(&spans, self.row(y));
            }
            if let (Some(&x0), Some(&x1)) = (spans.first(), spans.last()) {
                bounds = [
                    bounds[0].min(y),
                    bounds[1].min(x0),
                    y + 1,
                    bounds[3].max(x1),
                ];
            }
            rows.push(spans);
        }
        if bounds[0] >= bounds[2] {
            return Ok(Self::rect([0; 4]));
        }
        rows.truncate(usize::from(bounds[2] - top));
        rows.drain(..usize::from(bounds[0] - top));
        if rows.iter().all(|row| row == &[bounds[1], bounds[3]]) {
            rows.clear();
        }
        Ok(Self { bounds, rows })
    }

    // A large fill can be split into exact, disjoint QuickDraw rectangles.
    // A clip, in contrast, must be installed as a single region.
    fn large_region(&self, file: &mut Picture, clip: bool) -> Result<()> {
        if clip {
            return Err(failure("complex clip exceeds QuickDraw region capacity"));
        }
        let [mut y, _, end, _] = self.bounds;
        while y < end {
            operation::checkpoint()?;
            let row = self.row(y);
            let mut bottom = y + 1;
            while bottom < end && row == self.row(bottom) {
                bottom += 1;
            }
            for span in row.chunks_exact(2) {
                file.rect([y, span[0], bottom, span[1]]);
            }
            y = bottom;
        }
        Ok(())
    }

    pub(super) fn emit(&self, file: &mut Picture, clip: bool) -> Result<()> {
        if self.rectangular() {
            if clip {
                file.clip(self.bounds);
            } else {
                file.rect(self.bounds);
            }
            return Ok(());
        }
        let mut changes = Vec::new();
        let mut last: &[u16] = &[];
        let [top, _, bottom, _] = self.bounds;
        // 0x7fff is reserved as both end-of-line and end-of-region.
        if bottom == 32767 || self.bounds[3] == 32767 {
            return self.large_region(file, clip);
        }
        for y in top..=bottom {
            let row = if y == bottom { &[][..] } else { self.row(y) };
            if row != last {
                changes.push(y);
                let mut a = last.iter().peekable();
                let mut b = row.iter().peekable();
                while let (Some(x), Some(z)) = (a.peek(), b.peek()) {
                    match x.cmp(z) {
                        std::cmp::Ordering::Less => changes.push(*a.next().unwrap()),
                        std::cmp::Ordering::Greater => changes.push(*b.next().unwrap()),
                        std::cmp::Ordering::Equal => {
                            a.next();
                            b.next();
                        }
                    }
                }
                changes.extend(a);
                changes.extend(b);
                changes.push(32767);
                if changes.len() > 16377 {
                    return self.large_region(file, clip);
                }
                last = row;
            }
        }
        changes.push(32767);
        let size = i16::try_from(10 + 2 * changes.len())
            .map_err(|_| failure("QuickDraw region exceeds 32767 bytes"))?;
        file.words(&[if clip { 1 } else { 0x81 }, size.cast_unsigned()]);
        file.words(&self.bounds);
        file.words(&changes);
        Ok(())
    }
}

fn intersect(a: &[u16], b: &[u16]) -> Vec<u16> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let left = a[i].max(b[j]);
        let right = a[i + 1].min(b[j + 1]);
        if left < right {
            out.extend([left, right]);
        }
        if a[i + 1] < b[j + 1] {
            i += 2;
        } else {
            j += 2;
        }
    }
    out
}
