//! Clip guide paint to the retained branches of the selected projection.
//! Coordinates here are bottom-up until the final path conversion.

use super::{DrawOp, FillRule, Path2D, PixelRect, Point2D, Projection, ShapePath, Transform2D};
use crate::layout::AxisSide;
use crate::orchestrator::layers::GuidePiece;
use crate::Result;

type Span = (f64, f64);

pub(super) struct Branch {
    pub(super) path: Path2D,
    pub(super) outline: Option<Path2D>,
    pub(super) clips: Vec<DrawOp>,
    pub(super) advance: f64,
}

pub(super) struct Branches {
    panel: PixelRect,
    x: Vec<Span>,
    y: Vec<Span>,
}

impl Branches {
    pub(super) fn new(projection: &Projection) -> Result<Self> {
        let panel = projection.panel_box();
        let spans = |side, low: f64, high: f64, reversed| -> Result<Vec<Span>> {
            let mut spans = Vec::new();
            let mut start = if reversed { high } else { low };
            for (a, b) in projection.axis_scaled_gaps(side) {
                crate::operation::check()?;
                let end = projection.try_project_scaled_axis(side, a)?;
                spans.push((start.min(end), start.max(end)));
                start = projection.try_project_scaled_axis(side, b)?;
            }
            if !spans.is_empty() {
                let end = if reversed { low } else { high };
                spans.push((start.min(end), start.max(end)));
                if reversed {
                    spans.reverse();
                }
            }
            Ok(spans)
        };
        Ok(Self {
            panel,
            x: spans(
                AxisSide::Bottom,
                panel.x0,
                panel.x1,
                projection.x_reversed(),
            )?,
            y: spans(AxisSide::Left, panel.y0, panel.y1, projection.y_reversed())?,
        })
    }

    fn clip(
        &self,
        points: &[Point2D],
        height: f64,
        clips: &mut Vec<DrawOp>,
    ) -> Result<Option<PixelRect>> {
        let mut cell = self.panel;
        for (horizontal, spans) in [(true, &self.x), (false, &self.y)] {
            if spans.is_empty() {
                continue;
            }
            let axis = |p: &Point2D| if horizontal { p.x } else { p.y };
            let (lo, hi) = points
                .iter()
                .map(axis)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p), hi.max(p))
                });
            // Slanted pieces visit only one cell. A wide pen on one
            // branch cannot bleed across a narrow gap into another.
            let first = spans.partition_point(|&(_, end)| end < lo);
            let last = spans.partition_point(|&(start, _)| start <= hi);
            // Distinct limits can collapse to the same canonical pixel.
            // Their cell has no ink, even with a very wide pen.
            let mut active = spans[first..last]
                .iter()
                .copied()
                .filter(|(a, b)| a < b)
                .peekable();
            let Some((a, b)) = active.next() else {
                return Ok(None);
            };
            if active.peek().is_none() {
                if horizontal {
                    (cell.x0, cell.x1) = (a, b);
                } else {
                    (cell.y0, cell.y1) = (a, b);
                }
            } else {
                // A band or panel-spanning rule needs a union of strips.
                // Intersect the axes by nesting clips, never a grid of cells.
                let mut path = Path2D::new();
                for (a, b) in std::iter::once((a, b)).chain(active) {
                    crate::operation::check()?;
                    let rect = if horizontal {
                        Path2D::rect(a, height - self.panel.y1, b - a, self.panel.height())?
                    } else {
                        Path2D::rect(self.panel.x0, height - b, self.panel.width(), b - a)?
                    };
                    path = path.extend_path(&rect);
                }
                clips.push(DrawOp::BeginPathClip {
                    svg_d: path.to_svg_d(),
                    fill_rule: FillRule::NonZero,
                });
            }
        }
        if cell != self.panel {
            clips.push(DrawOp::BeginRectClip(cell));
        }
        Ok(Some(cell))
    }

    pub(super) fn path(
        &self,
        mut piece: GuidePiece,
        band: bool,
        transform: &Transform2D,
        height: f64,
    ) -> Result<Option<ShapePath<'static>>> {
        let mut clips = Vec::new();
        let Some(cell) = self.clip(&piece.points, height, &mut clips)? else {
            return Ok(None);
        };
        let mut advance = 0.;
        if !band && !clips.is_empty() {
            if !piece.from_start {
                advance = continue_cut(&mut piece.points, 0, 1, cell);
            }
            if !piece.to_end {
                let last = piece.points.len() - 1;
                continue_cut(&mut piece.points, last, last - 1, cell);
            }
        }
        let css = |p: &Point2D| {
            transform
                .after_affines()
                .iter()
                .fold((p.x, height - p.y), |point, affine| affine.apply(point))
        };
        let path = Path2D::from_points(piece.points.iter().map(css), band)?;
        // A band can start or stop inside a gap. Close the fill but never
        // stroke the artificial edge at which the visible branch starts.
        let outline = if band && !(piece.from_start && piece.to_end) {
            let points = &mut piece.points;
            if !piece.to_end {
                points.rotate_left(2);
            }
            Some(if piece.from_start || piece.to_end {
                Path2D::from_points(points.iter().map(css), false)?
            } else {
                Path2D::from_points(points[..2].iter().map(css), false)?
                    .extend_path(&Path2D::from_points(points[2..].iter().map(css), false)?)
            })
        } else {
            None
        };
        Ok(Some(if clips.is_empty() && outline.is_none() {
            ShapePath::Plain(path)
        } else {
            ShapePath::Branch(Box::new(Branch {
                path,
                outline,
                clips,
                advance,
            }))
        }))
    }
}

/// At an oblique cut a cap would round off the stroke *inside* the
/// retained cell. Continue its tangent to the furthest projection of the
/// cell along it. Only true source endpoints retain their caps.
fn continue_cut(points: &mut [Point2D], end: usize, neighbor: usize, cell: PixelRect) -> f64 {
    let p = points[end];
    let dx = p.x - points[neighbor].x;
    let dy = p.y - points[neighbor].y;
    let length = dx.hypot(dy);
    if length == 0. {
        return 0.;
    }
    let x = if dx < 0. { cell.x0 } else { cell.x1 };
    let y = if dy < 0. { cell.y0 } else { cell.y1 };
    let extra = ((x - p.x) * dx + (y - p.y) * dy) / length;
    points[end] = Point2D::new(p.x + extra * (dx / length), p.y + extra * (dy / length));
    extra
}
