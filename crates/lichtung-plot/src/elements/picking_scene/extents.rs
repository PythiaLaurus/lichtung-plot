//! Ink of a picked owner, distinct from the padded boxes used for hit searches.
use super::{
    builtin_open_stroke, builtin_open_stroke_bez, builtin_polygon_bez, builtin_polygon_stroke,
    close_for_fill, geometry, krect_intersect, krect_to_rect, rect_to_krect, ExpandedStroke,
    PickLeaf, PickLeafGeom, ZeroCap,
};
use crate::layout::{InkExtent, Rect};
use crate::render::ink::Precision;
use crate::render::vector::{dash_demand, MAX_RASTER_DASHES};
use crate::style::{FillRule, LineCap, LineJoin};
use crate::Result;
use kurbo::{Affine, ParamCurveArclen, PathEl, Point, Rect as KRect};

fn expanded_stroke_ink(pen: &ExpandedStroke, clip: Rect) -> Result<InkExtent> {
    let mut ink = if pen.outline.is_empty() {
        InkExtent::Empty
    } else {
        geometry::filled_path(&pen.outline, FillRule::NonZero, clip, Precision::Continuous)?
    };
    for &cap in &pen.zero_caps {
        crate::operation::check()?;
        ink = ink.union(match cap {
            ZeroCap::Disk { cx, cy, r } => {
                geometry::ellipse_band(Point::new(cx, cy), (r, r), None, Affine::IDENTITY, clip)?
            }
            ZeroCap::OrientedSquare {
                cx,
                cy,
                tx,
                ty,
                half,
            } => geometry::rectangle(
                Rect::new(-half, -half, 2. * half, 2. * half)?,
                Affine::new([tx, ty, -ty, tx, cx, cy]),
                clip,
            )?,
        });
    }
    Ok(ink)
}

impl PickLeaf {
    // A placement scales the pen with the object. Clip in the same coordinates
    // as the frozen outline, then map the surviving ink to page space.
    fn ink_bounds(&self) -> Result<Option<KRect>> {
        if let PickLeafGeom::BuiltinPolygonStroke {
            center,
            shape,
            radius,
            width,
            ..
        } = &self.geom
        {
            let bez = builtin_polygon_bez(*center, *shape, *radius);
            let stroke = builtin_polygon_stroke(*width);
            return Ok(ExpandedStroke::build(&bez, &stroke).bounds);
        }
        let PickLeafGeom::PathStroke {
            bez,
            stroke,
            expanded,
            object_bbox,
            ..
        } = &self.geom
        else {
            return Ok(Some(self.bounds));
        };
        let radius = stroke.width * 0.5;
        if stroke.dashes.is_empty() {
            // Segments have no joins. Resolve their caps analytically without
            // retaining a tessellated stroke for every independent observation.
            if let [PathEl::MoveTo(a), PathEl::LineTo(b)] = bez.elements() {
                let delta = *b - *a;
                let length = delta.hypot();
                if length == 0. && stroke.cap == LineCap::Butt {
                    return Ok(None);
                }
                let (x, y) = if length == 0. || stroke.cap == LineCap::Round {
                    (radius, radius)
                } else {
                    let (dx, dy) = (delta.x.abs() / length, delta.y.abs() / length);
                    if stroke.cap == LineCap::Square {
                        let pad = radius * (dx + dy);
                        (pad, pad)
                    } else {
                        (radius * dy, radius * dx)
                    }
                };
                return Ok(Some(object_bbox.inflate(x, y)));
            }
            // A round line sweeps a disk. Keep long scientific lines lazy.
            if stroke.cap == LineCap::Round
                && stroke.join == LineJoin::Round
                && bez.segments().next().is_some()
            {
                return Ok(Some(object_bbox.inflate(radius, radius)));
            }
        } else {
            // A compact SVG operand can exceed raster dash capacity.
            let mut length = 0.;
            for s in bez.segments() {
                crate::operation::check()?;
                length += s.arclen(1e-4);
            }
            if dash_demand(length, &stroke.dashes) > f64::from(MAX_RASTER_DASHES) {
                return Ok(Some(self.bounds));
            }
        }
        Ok(expanded
            .get_or_init(|| ExpandedStroke::build(bez, stroke))
            .bounds)
    }

    fn intersect_ink(&self, clip: Rect) -> Result<InkExtent> {
        let disk = |cx, cy, r| {
            geometry::ellipse_band(Point::new(cx, cy), (r, r), None, Affine::IDENTITY, clip)
        };
        match &self.geom {
            PickLeafGeom::PathFill {
                bez, rule, closed, ..
            } => geometry::filled_path(
                closed.get_or_init(|| close_for_fill(bez)),
                *rule,
                clip,
                Precision::Continuous,
            ),
            PickLeafGeom::PathStroke {
                bez,
                stroke,
                expanded,
                ..
            } => {
                // A dashed operand we couldn't expand for its extent stays lazy.
                if !stroke.dashes.is_empty() && expanded.get().is_none() {
                    return Ok(InkExtent::Unknown);
                }
                let pen = expanded.get_or_init(|| ExpandedStroke::build(bez, stroke));
                expanded_stroke_ink(pen, clip)
            }
            PickLeafGeom::Circle { cx, cy, r, .. } => disk(*cx, *cy, *r),
            PickLeafGeom::CircleStroke {
                cx, cy, r, half_w, ..
            } => {
                let (outer, inner) = (r + half_w, r - half_w);
                geometry::ellipse_band(
                    Point::new(*cx, *cy),
                    (outer, outer),
                    Some((inner, inner)),
                    Affine::IDENTITY,
                    clip,
                )
            }
            PickLeafGeom::BuiltinPolygonFill {
                center,
                shape,
                radius,
                ..
            } => {
                let bez = builtin_polygon_bez(*center, *shape, *radius);
                geometry::filled_path(&bez, FillRule::NonZero, clip, Precision::Continuous)
            }
            PickLeafGeom::BuiltinPolygonStroke {
                center,
                shape,
                radius,
                width,
                ..
            } => {
                let bez = builtin_polygon_bez(*center, *shape, *radius);
                let stroke = builtin_polygon_stroke(*width);
                let pen = ExpandedStroke::build(&bez, &stroke);
                expanded_stroke_ink(&pen, clip)
            }
            PickLeafGeom::BuiltinOpenStroke {
                center,
                shape,
                radius,
                width,
                ..
            } => {
                let bez = builtin_open_stroke_bez(*center, *shape, *radius);
                let stroke = builtin_open_stroke(*width);
                let pen = ExpandedStroke::build(&bez, &stroke);
                expanded_stroke_ink(&pen, clip)
            }
            _ => Ok(InkExtent::Unknown),
        }
    }

    pub(super) fn owner_bounds(
        &self,
        clip: Option<KRect>,
    ) -> Result<Option<(KRect, Option<KRect>)>> {
        let (local, transform) = match &self.geom {
            PickLeafGeom::Placed { local, transform } => (local.as_ref(), *transform),
            _ => (self, Affine::IDENTITY),
        };
        let Some(bounds) = local.ink_bounds()? else {
            return Ok(None);
        };
        let ink = transform.transform_rect_bbox(bounds);
        let Some(candidate) = clip
            .and_then(|clip| krect_intersect(clip, ink))
            .filter(|b| b.width() > 0. && b.height() > 0.)
        else {
            return Ok(Some((ink, None)));
        };
        if candidate == ink {
            return Ok(Some((ink, Some(ink))));
        }
        let local_clip = transform.inverse().transform_rect_bbox(candidate);
        let Some(rect) = krect_to_rect(local_clip) else {
            return Ok(Some((ink, Some(candidate))));
        };
        let visible = match local.intersect_ink(rect)? {
            InkExtent::Empty => None,
            InkExtent::Bounds(r) => {
                krect_intersect(candidate, transform.transform_rect_bbox(rect_to_krect(r)))
            }
            InkExtent::Unknown => Some(candidate),
        };
        Ok(Some((ink, visible)))
    }
}
