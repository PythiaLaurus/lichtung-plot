//! A clipped pen visits the route only once, even if different passes
//! coincide on the page. Cut the complete nonzero fill before bending.
use super::{unsupported, Station};
use crate::render::region::{union_clipped_regions, RegionComponent, RegionTarget};
use crate::style::FillRule;
use crate::Result;
use kurbo::{Affine, BezPath, Point, Rect, Shape, Vec2};

struct Port {
    x: f64,
    // The one-sided tangent extension in command coordinates.
    frame: Affine,
}

pub(super) struct Clip {
    left: Port,
    right: Port,
}

impl Clip {
    pub(super) fn new(station: &Station<'_>, pivot: Vec2) -> Result<Option<Self>> {
        let Some(ports) = station.ports else {
            return Ok(None);
        };
        let port = |i: usize| {
            let limit = [ports.limits.0, ports.limits.1][i];
            let (point, tangent) = ports.frames[i];
            let (x, t) = if station.flipped {
                (station.pen.1.difference(limit), -tangent)
            } else {
                (limit.difference(station.pen.0), tangent)
            };
            let p = point - pivot - t * x;
            Port {
                x,
                frame: Affine::new([t.x, t.y, -t.y, t.x, p.x, p.y]),
            }
        };
        let left = port(usize::from(station.flipped));
        let right = port(usize::from(!station.flipped));
        if left.x >= right.x {
            return Err(unsupported("unrepresentable terminal pen window"));
        }
        Ok(Some(Self { left, right }))
    }

    pub(super) fn extension(&self, x: f64) -> Option<Point> {
        let port = if x <= self.left.x {
            &self.left
        } else if x >= self.right.x {
            &self.right
        } else {
            return None;
        };
        Some(port.frame * Point::new(x, 0.))
    }

    // Only port crossings need a region operation. The two discarded
    // fragments still contribute their actual affine extrema to page ink.
    pub(super) fn split(&self, path: BezPath) -> Result<(BezPath, Option<Rect>)> {
        let bounds = path.control_box();
        let (a, b) = (self.left.x, self.right.x);
        if bounds.x0 >= a && bounds.x1 <= b {
            return Ok((path, None));
        }
        if bounds.x1 <= a || bounds.x0 >= b {
            let port = if bounds.x1 <= a {
                &self.left
            } else {
                &self.right
            };
            return Ok((BezPath::new(), Some((port.frame * path).bounding_box())));
        }
        let outer = bounds.inflate(1., 1.);
        let slice = |lo, hi| {
            let mask = Rect::new(lo, outer.y0, hi, outer.y1).to_path(0.);
            union_clipped_regions(
                &[&path, &mask].map(|path| RegionComponent {
                    path,
                    fill_rule: FillRule::NonZero,
                }),
                &[RegionTarget {
                    shape: 0,
                    clips: &[1],
                }],
            )
        };
        let mut extra = None::<Rect>;
        for (port, lo, hi) in [(&self.left, outer.x0, a), (&self.right, b, outer.x1)] {
            if lo < hi {
                let tail = slice(lo, hi)?;
                if !tail.is_empty() {
                    let rect = (port.frame * tail).bounding_box();
                    extra = Some(extra.map_or(rect, |r| r.union(rect)));
                }
            }
        }
        Ok((slice(a, b)?, extra))
    }
}
