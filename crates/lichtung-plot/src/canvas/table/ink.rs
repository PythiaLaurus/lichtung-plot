//! Project table grid coordinates once. All backends replay these same
//! cell-local vector operands and clip regions, in root CSS coordinates.
use super::{borders::Segment, CellOwner, Entry, TableSource};
use crate::{
    coordinates::{space::FrameContext, Affine2D, Transform2D},
    layout::{kernel::FeedbackRound, PixelRect},
    orchestrator::elements_draw::{resolve_paint, resolve_stroke},
    plots::CellSide,
    render::{
        backend::{with_clip, Backend},
        geometry::{GeometryBox, GeometrySnapshot},
        vector::{CanonicalVectorPath, FrozenPath},
    },
    style::FillRule,
    Result,
};

pub(super) struct Grid<'a> {
    pub body: PixelRect,
    pub x: &'a [f64],
    pub y: &'a [f64],
    pub height: f64,
}

impl Grid<'_> {
    fn x(&self, i: usize) -> f64 {
        self.body.x0 + self.x[i]
    }
    fn y(&self, i: usize) -> f64 {
        self.body.y1 - self.y[i]
    }

    pub(super) fn rect(&self, cell: &Entry) -> PixelRect {
        PixelRect::new(
            self.x(cell.column),
            self.x(cell.column + cell.span[1]),
            self.y(cell.row + cell.span[0]),
            self.y(cell.row),
        )
    }

    fn local(&self, rect: PixelRect) -> Result<FrameContext<'static>> {
        Ok(FrameContext::local_only(rect.width(), rect.height())
            .with_post_affine(Affine2D::translate(rect.x0, self.height - rect.y1)?))
    }

    pub(super) fn fill(
        &self,
        source: &TableSource,
        cell: &Entry,
        rect: PixelRect,
    ) -> Result<Option<Ink>> {
        let Some(paint) = &cell.fill else {
            return Ok(None);
        };
        if rect.width() <= 0. || rect.height() <= 0. {
            return Ok(None);
        }
        let fill = resolve_paint(
            paint,
            &Transform2D::local(),
            &self.local(rect)?,
            &source.theme,
        )?;
        let (x0, x1, top, bottom) = (
            rect.x0,
            rect.x1,
            self.height - rect.y1,
            self.height - rect.y0,
        );
        Ok(Some(Ink {
            owner: cell.owner,
            clip: rect,
            path: CanonicalVectorPath {
                contour: FrozenPath::exact(
                    crate::elements::Path2D::from_points(
                        [(x0, top), (x1, top), (x1, bottom), (x0, bottom)],
                        true,
                    )?,
                    format!("M {x0} {top} H {x1} V {bottom} H {x0} Z"),
                ),
                fill: Some(fill),
                stroke: None,
                fill_rule: FillRule::NonZero,
            },
        }))
    }

    pub(super) fn border(&self, source: &TableSource, segment: &Segment) -> Result<Option<Ink>> {
        let cell = &source.entries[segment.owner];
        let rect = self.rect(cell);
        let half = segment.stroke.get_width() / 2.;
        let shift = if segment.shared { 0. } else { half };
        // Exposed edges lie within their sole owner. Shared edges sit on
        // the common boundary; their two neighbors have each reserved half.
        let (clip, contour) = match segment.side {
            CellSide::Top | CellSide::Bottom => {
                let (left, right) = (self.x(segment.start), self.x(segment.end));
                let y = if segment.side == CellSide::Top {
                    rect.y1 - shift
                } else {
                    rect.y0 + shift
                };
                (
                    PixelRect::new(left, right, y - half, y + half),
                    FrozenPath::exact(
                        crate::elements::Path2D::from_points(
                            [(left, self.height - y), (right, self.height - y)],
                            false,
                        )?,
                        format!("M {left} {} H {right}", self.height - y),
                    ),
                )
            }
            CellSide::Left | CellSide::Right => {
                let (top, bottom) = (self.y(segment.start), self.y(segment.end));
                let x = if segment.side == CellSide::Left {
                    rect.x0 + shift
                } else {
                    rect.x1 - shift
                };
                (
                    PixelRect::new(x - half, x + half, bottom, top),
                    FrozenPath::exact(
                        crate::elements::Path2D::from_points(
                            [(x, self.height - top), (x, self.height - bottom)],
                            false,
                        )?,
                        format!("M {x} {} V {}", self.height - top, self.height - bottom),
                    ),
                )
            }
        };
        if clip.width() <= 0. || clip.height() <= 0. {
            return Ok(None);
        }
        let mut stroke = resolve_stroke(
            &segment.stroke,
            &Transform2D::local(),
            &self.local(rect)?,
            &source.theme,
        )?;
        // A line has a degenerate SVG object box. Anchor gradients to the
        // winning cell, consistently across all parts of a split side.
        let object = Some((
            rect.x0,
            self.height - rect.y1,
            rect.x1,
            self.height - rect.y0,
        ));
        stroke.paint.anchor(object)?;
        if let Some(gap) = &mut stroke.gap_paint {
            gap.anchor(object)?;
        }
        Ok(Some(Ink {
            owner: cell.owner,
            clip,
            path: CanonicalVectorPath {
                contour,
                fill: None,
                stroke: Some(stroke),
                fill_rule: FillRule::NonZero,
            },
        }))
    }
}

pub(super) struct Ink {
    owner: CellOwner,
    clip: PixelRect,
    path: CanonicalVectorPath,
}

impl Ink {
    pub(super) fn observe(&self, round: &mut FeedbackRound) -> Result<()> {
        self.owner.at.observe(round)?;
        round.observe_box(self.clip)?;
        if let Some(stroke) = &self.path.stroke {
            round.observe_number(stroke.width)?;
        }
        Ok(())
    }

    pub(super) fn paint(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |backend| {
            self.owner
                .paint(backend, |backend| backend.draw_vector_path(&self.path))
        })
    }

    pub(super) fn geometry(&self, geometry: &mut GeometrySnapshot) -> Result<()> {
        let rect = self.clip;
        geometry.record(
            Some(GeometryBox {
                left: rect.x0,
                right: rect.x1,
                bottom: rect.y0,
                top: rect.y1,
                weight: 1.,
            }),
            Some(rect),
        )
    }
}
