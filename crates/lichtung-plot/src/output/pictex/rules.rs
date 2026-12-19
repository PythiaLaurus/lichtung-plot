//! Decompose final pen outlines and fills into TeX rules. Orthogonal edges
//! need only the exact vertex ordinates; curved or oblique edges use short
//! bands, like PiCTeX's own shading, without a raster surface.
use super::unsupported;
use crate::{operation, render::ink::geometry::close_for_fill, style::FillRule, Result};
use kurbo::{BezPath, PathEl, Point, Rect};

#[expect(
    clippy::float_cmp,
    reason = "only exactly axis-aligned masks permit rectangular clipping"
)]
pub(super) fn rectangle(path: &BezPath) -> bool {
    use PathEl::{ClosePath as Z, LineTo as L, MoveTo as M};
    let elements = path.elements();
    let elements = elements.strip_suffix(&[Z]).unwrap_or(elements);
    let [M(a), L(b), L(c), L(d), rest @ ..] = elements else {
        return false;
    };
    (rest.is_empty() || rest == [L(*a)])
        && ((a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y)
            || (a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x))
}

struct Edge {
    low: Point,
    high: Point,
    sign: i32,
}

impl Edge {
    fn x(&self, y: f64) -> f64 {
        self.low.x + (self.high.x - self.low.x) * ((y - self.low.y) / (self.high.y - self.low.y))
    }
}

pub(super) fn decompose(
    path: &BezPath,
    rule: FillRule,
    bounds: Rect,
    mut emit: impl FnMut(Rect) -> Result<()>,
) -> Result<()> {
    let mut flat = BezPath::new();
    kurbo::flatten(close_for_fill(path), 0.02, |el| flat.push(el));
    let mut edges = Vec::new();
    let mut levels = vec![bounds.y0, bounds.y1];
    for seg in flat.segments() {
        use kurbo::ParamCurve;
        operation::check()?;
        let (a, b) = (seg.start(), seg.end());
        if (a.y - b.y) == 0. {
            continue;
        }
        let (low, high, sign) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
        if low.y >= bounds.y1 || high.y <= bounds.y0 {
            continue;
        }
        levels.extend([low.y.max(bounds.y0), high.y.min(bounds.y1)]);
        edges.push(Edge { low, high, sign });
    }
    levels.sort_unstable_by(f64::total_cmp);
    levels.dedup();
    edges.sort_unstable_by(|a, b| a.low.y.total_cmp(&b.low.y));
    let mut pending = edges.iter().peekable();
    let mut active: Vec<&Edge> = Vec::new();
    let mut crossings = Vec::new();
    for pair in levels.windows(2) {
        operation::check()?;
        let (bottom, top) = (pair[0], pair[1]);
        active.retain(|e| e.high.y > bottom);
        while let Some(edge) = pending.next_if(|e| e.low.y <= bottom) {
            active.push(edge);
        }
        // Bound the normal displacement of each approximated edge.
        let drift = active
            .iter()
            .map(|e| (e.x(top) - e.x(bottom)).abs())
            .fold(0., f64::max);
        let bands = ((top - bottom).min(drift) / 0.12).ceil().max(1.);
        let step = (top - bottom) / bands;
        for i in (0_u32..).take_while(|&i| f64::from(i) < bands) {
            operation::check()?;
            let y = bottom + f64::from(i) * step;
            crossings.clear();
            crossings.extend(active.iter().map(|e| (e.x(y + step * 0.5), e.sign)));
            crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            let mut left = None;
            for &(x, sign) in &crossings {
                winding += sign;
                let inside = match rule {
                    FillRule::EvenOdd => winding % 2 != 0,
                    FillRule::NonZero => winding != 0,
                };
                if inside {
                    left.get_or_insert(x.max(bounds.x0));
                } else if let Some(start) = left.take() {
                    let end = x.min(bounds.x1);
                    if end > start {
                        emit(Rect::new(start, y, end, y + step))?;
                    }
                }
            }
            if winding != 0 {
                return Err(unsupported("unbalanced contour"));
            }
        }
    }
    Ok(())
}
