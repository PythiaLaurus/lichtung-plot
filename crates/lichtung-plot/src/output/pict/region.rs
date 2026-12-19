//! Intersect clip paths, glyphs and strokes as ordered horizontal spans.
//! Both vector and image records consume the same disjoint rectangles.
use super::{failure, Bounds};
use crate::{operation, style::FillRule, Result};
use kurbo::{BezPath, PathEl, Point, Shape};

#[derive(Clone, Debug)]
pub(super) struct Region {
    pub bounds: Bounds,
    // A rectangle needs no per-row spans.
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
    fn rectangular(&self) -> bool {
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

    // ImageIO paints a complex QuickDraw region as its bounding box and
    // ignores nontrivial clips. Coalesce equal rows without filling holes.
    pub(super) fn rectangles(&self, mut emit: impl FnMut(Bounds) -> Result<()>) -> Result<()> {
        if self.rectangular() {
            return emit(self.bounds);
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
                emit([y, span[0], bottom, span[1]])?;
            }
            y = bottom;
        }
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
