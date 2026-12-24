//! Marker footprints from the winning native or vector operands, including
//! unlabelled observations. The leader uses the contour, not the envelope.

use crate::{
    data::source::{reserve_source, sort_source_by},
    elements::{
        drawn_store::{ScatterPointMeta, TaggedDrawOps},
        picking_scene::vector_contours,
    },
    orchestrator::elements_draw::DrawOp,
    render::{
        backend::{reserve_text_records, Point2D, PointStyle, POLYGON_MITER_LIMIT},
        primitives::{CanonicalMarkers, CanonicalScatter},
    },
    style::{LineCap, LineJoin},
    Error, Result,
};
use kurbo::{BezPath, Line, Point, Rect, Shape};

#[derive(Default)]
pub(crate) struct Markers(Vec<Marker>);

struct Marker {
    slot: usize,
    bounds: Rect,
    edge: Edge,
}

enum Edge {
    Circle(f64),
    Paths(Vec<BezPath>),
}

impl Markers {
    #[expect(
        clippy::too_many_lines,
        reason = "extracts label repulsion contours for every CanonicalMarkers geometry family"
    )]
    pub(crate) fn native(
        &mut self,
        points: &[Point2D],
        style: &PointStyle,
        meta: &[ScatterPointMeta],
        height: f64,
        visible: impl Fn(usize) -> bool,
    ) -> Result<()> {
        let scatter = CanonicalScatter::new(points, style, height, None)?;
        let pen = scatter
            .outline
            .filter(|(c, _)| c.get_alpha() > 0.)
            .map_or(0., |(_, w)| w.value());
        if scatter.color.get_alpha() == 0. && pen == 0. {
            return Ok(());
        }
        reserve_source(&mut self.0, points.len())?;
        match scatter.markers {
            CanonicalMarkers::Circles { points, radius } => {
                let r = radius.value() + pen / 2.;
                for (p, m) in points.into_iter().zip(meta) {
                    crate::operation::check()?;
                    let slot = m.row_slot.expect("point row");
                    if !visible(slot) {
                        continue;
                    }
                    let pt = p.value();
                    self.0.push(Marker {
                        slot,
                        bounds: Rect::new(pt.x - r, pt.y - r, pt.x + r, pt.y + r),
                        edge: Edge::Circle(r),
                    });
                }
            }
            CanonicalMarkers::HollowCircles {
                points,
                centerline_radius,
                stroke_width,
                ..
            } => {
                let sw = stroke_width.value();
                if scatter.color.get_alpha() == 0. || sw <= 0. {
                    return Ok(());
                }
                let r = centerline_radius.value() + sw / 2.;
                for (p, m) in points.into_iter().zip(meta) {
                    crate::operation::check()?;
                    let slot = m.row_slot.expect("point row");
                    if !visible(slot) {
                        continue;
                    }
                    let pt = p.value();
                    self.0.push(Marker {
                        slot,
                        bounds: Rect::new(pt.x - r, pt.y - r, pt.x + r, pt.y + r),
                        edge: Edge::Circle(r),
                    });
                }
            }
            CanonicalMarkers::Polygons {
                points,
                shape,
                radius,
            } => {
                let offsets =
                    crate::render::coordinates::BuiltinPolygonOffsets::top_down(shape, radius);
                for (p, m) in points.into_iter().zip(meta) {
                    crate::operation::check()?;
                    let slot = m.row_slot.expect("point row");
                    if !visible(slot) {
                        continue;
                    }
                    let (verts, len) = offsets.materialize(p);
                    let vertices = &verts[..len];
                    let mut path = BezPath::new();
                    path.move_to(Point::new(vertices[0].x.value(), vertices[0].y.value()));
                    for vertex in &vertices[1..] {
                        path.line_to(Point::new(vertex.x.value(), vertex.y.value()));
                    }
                    path.close_path();
                    if pen > 0. {
                        path = crate::render::ink::stroke_outline(
                            path.iter(),
                            pen,
                            LineCap::Butt,
                            LineJoin::Miter,
                            POLYGON_MITER_LIMIT,
                        );
                    }
                    self.0.push(Marker {
                        slot,
                        bounds: path.bounding_box(),
                        edge: Edge::Paths(vec![path]),
                    });
                }
            }
            CanonicalMarkers::HollowPolygons {
                points,
                shape,
                radius,
                stroke_width,
            } => {
                let sw = stroke_width.value();
                if scatter.color.get_alpha() == 0. || sw <= 0. {
                    return Ok(());
                }
                let offsets =
                    crate::render::coordinates::BuiltinPolygonOffsets::top_down(shape, radius);
                for (p, m) in points.into_iter().zip(meta) {
                    crate::operation::check()?;
                    let slot = m.row_slot.expect("point row");
                    if !visible(slot) {
                        continue;
                    }
                    let (verts, len) = offsets.materialize(p);
                    let vertices = &verts[..len];
                    let mut path = BezPath::new();
                    path.move_to(Point::new(vertices[0].x.value(), vertices[0].y.value()));
                    for vertex in &vertices[1..] {
                        path.line_to(Point::new(vertex.x.value(), vertex.y.value()));
                    }
                    path.close_path();
                    let stroked = crate::render::ink::stroke_outline(
                        path.iter(),
                        sw,
                        LineCap::Butt,
                        LineJoin::Miter,
                        POLYGON_MITER_LIMIT,
                    );
                    self.0.push(Marker {
                        slot,
                        bounds: stroked.bounding_box(),
                        edge: Edge::Paths(vec![stroked]),
                    });
                }
            }
            CanonicalMarkers::OpenStrokes {
                points,
                shape,
                radius,
                stroke_width,
            } => {
                let sw = stroke_width.value();
                if scatter.color.get_alpha() == 0. || sw <= 0. {
                    return Ok(());
                }
                let offsets =
                    crate::render::coordinates::BuiltinOpenStrokeOffsets::top_down(shape, radius);
                for (p, m) in points.into_iter().zip(meta) {
                    crate::operation::check()?;
                    let slot = m.row_slot.expect("point row");
                    if !visible(slot) {
                        continue;
                    }
                    let mut path = BezPath::new();
                    for &((ox0, oy0), (ox1, oy1)) in offsets.as_slice() {
                        let x0 =
                            crate::render::coordinates::CanonicalCoordinate::from_quanta(p.x + ox0)
                                .value();
                        let y0 =
                            crate::render::coordinates::CanonicalCoordinate::from_quanta(p.y + oy0)
                                .value();
                        let x1 =
                            crate::render::coordinates::CanonicalCoordinate::from_quanta(p.x + ox1)
                                .value();
                        let y1 =
                            crate::render::coordinates::CanonicalCoordinate::from_quanta(p.y + oy1)
                                .value();
                        path.move_to(Point::new(x0, y0));
                        path.line_to(Point::new(x1, y1));
                    }
                    let stroked = crate::render::ink::stroke_outline(
                        path.iter(),
                        sw,
                        LineCap::Round,
                        LineJoin::Round,
                        POLYGON_MITER_LIMIT,
                    );
                    self.0.push(Marker {
                        slot,
                        bounds: stroked.bounding_box(),
                        edge: Edge::Paths(vec![stroked]),
                    });
                }
            }
        }
        Ok(())
    }

    pub(crate) fn vector(&mut self, tagged: &TaggedDrawOps) -> Result<()> {
        let mut index = std::collections::HashMap::new();
        for span in &tagged.spans {
            crate::operation::check()?;
            let Some(slot) = span.meta.row_slot else {
                continue;
            };
            let ops = &tagged.ops[span.start as usize..span.end as usize];
            for op in ops {
                let DrawOp::Path(path) = op else { continue };
                vector_contours(path, |contour| {
                    if contour.is_empty() {
                        return Ok(());
                    }
                    let b = contour.bounding_box();
                    if !b.is_finite() {
                        return Err(Error::Render("invalid marker ink bounds".into()));
                    }
                    index.try_reserve(1).map_err(|e| {
                        Error::Render(format!("marker index allocation: {e}").into())
                    })?;
                    let i = *index.entry(slot).or_insert(self.0.len());
                    if i == self.0.len() {
                        reserve_text_records(&mut self.0, 1)?;
                        self.0.push(Marker {
                            slot,
                            bounds: b,
                            edge: Edge::Paths(Vec::new()),
                        });
                    }
                    let marker = &mut self.0[i];
                    marker.bounds = marker.bounds.union(b);
                    let Edge::Paths(paths) = &mut marker.edge else {
                        unreachable!()
                    };
                    reserve_text_records(paths, 1)?;
                    paths.push(contour);
                    Ok(())
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn bounds(
        &mut self,
        panel: Rect,
    ) -> Result<impl Iterator<Item = (usize, Rect)> + '_> {
        sort_source_by(&mut self.0, |a, b| a.slot.cmp(&b.slot))?;
        Ok(self
            .0
            .iter()
            .map(move |m| (m.slot, m.bounds.intersect(panel)))
            .filter(|(_, b)| b.width() > 0. && b.height() > 0.))
    }

    pub(super) fn contact(&self, slot: usize, anchor: Point, target: Point) -> Result<Point> {
        let Ok(index) = self.0.binary_search_by_key(&slot, |m| m.slot) else {
            return Ok(anchor);
        };
        let line = Line::new(anchor, target);
        let step = target - anchor;
        let t = match &self.0[index].edge {
            Edge::Circle(r) => *r / step.hypot(),
            Edge::Paths(paths) => {
                let mut last = 0_f64;
                for segment in paths.iter().flat_map(BezPath::segments) {
                    crate::operation::check()?;
                    for hit in segment.intersect_line(line) {
                        last = last.max(hit.line_t);
                    }
                }
                last
            }
        };
        Ok(anchor + step * t.min(1.))
    }
}
