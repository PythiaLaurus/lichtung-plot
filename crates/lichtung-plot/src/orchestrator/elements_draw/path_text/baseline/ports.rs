//! A terminal normal cuts just the visit incident on that end. Follow Q
//! only while its projection on the endpoint tangent increases. Once the
//! route turns back, even a coincident later pass owns a different frame.

use super::{Curve, Part, Station};
use crate::layout::text::{
    path::{PathPlan, TravelClip, UnitClip},
    ResolvedTextContent,
};
use crate::{Error, Result};
use kurbo::{BezPath, ParamCurve, ParamCurveDeriv, Point, Rect, Shape, Vec2};

impl Station<'_> {
    pub(in super::super) fn clip_units(
        &self,
        path: &mut PathPlan,
        text: &ResolvedTextContent,
        reverse: bool,
        pivot: Vec2,
    ) -> Result<()> {
        let Some(ports) = self.ports else {
            return Ok(());
        };
        let line = &text.lines[0];
        if self.straight_clip {
            path.clip = Some(TravelClip::new(
                ports.map(|p| p.0),
                self.tangent,
                pivot,
                line,
            )?);
            return Ok(());
        }

        // Work with the actual displaced ink, not just pen intervals.
        // In particular an entirely off-guide unit may paint back inside.
        let units = &path.metrics.units;
        let mut boxes =
            crate::data::source::collect_source(units.iter().map(|_| Ok(None::<Rect>)))?;
        line.visit_ink(text.style.paint, Some(path), |i, ink| {
            crate::operation::check()?;
            let rect = units[i].transform().transform_rect_bbox(ink.rect());
            boxes[i] = Some(boxes[i].map_or(rect, |prior| prior.union(rect)));
            Ok(())
        })?;
        let mut masks =
            crate::data::source::collect_source(units.iter().map(|_| Ok(None::<UnitClip>)))?;
        for (end, (point, tangent)) in ports.into_iter().enumerate() {
            let point = point - pivot;
            let tail = end == 1;
            let inward = if tail { -tangent } else { tangent };
            let axis = if reverse { -tangent } else { tangent };
            let mut prior = if tail ^ reverse { self.length } else { 0. };
            for step in 0..units.len() {
                crate::operation::check()?;
                let i = if tail ^ self.flipped {
                    units.len() - 1 - step
                } else {
                    step
                };
                let Some(bounds) = boxes[i] else { continue };
                // Ask for a direction certificate only if this plane could
                // actually cut ink. Keep the intervening travel in the test.
                let nearest = Point::new(
                    if inward.x >= 0. { bounds.x0 } else { bounds.x1 },
                    if inward.y >= 0. { bounds.y0 } else { bounds.y1 },
                );
                if (nearest - point).dot(inward) >= 0. {
                    continue;
                }
                let (a, b) = units[i].pen;
                let (lo, hi) = self.pen_stations(a, b);
                let station = lo.midpoint(hi).clamp(0., self.length);
                let s = if reverse {
                    self.length - station
                } else {
                    station
                };
                if !self.part.forward(prior.min(s), prior.max(s), axis)? {
                    // A single rigid unit spanning a turn and the port
                    // cannot be assigned two different visits.
                    if (tail && hi > self.length) || (!tail && lo < 0.) {
                        return Err(Error::Render(format!(
                            "pathtext unit {lo}..{hi} turns back before clip port {end}; cannot establish a local cut"
                        ).into()));
                    }
                    break;
                }
                prior = s;
                trim(&mut masks[i], bounds, point, inward)?;
            }
        }
        path.unit_clips = masks;
        Ok(())
    }
}

// Q' is a positive multiple of P' on each admitted parallel. Test the
// whole intervening interval, never just the tangent of the next glyph.
impl Part {
    fn forward(&self, lo: f64, hi: f64, axis: Vec2) -> Result<bool> {
        if lo >= hi {
            return Ok(true);
        }
        let mut forward = true;
        self.visit_interval(lo, hi, |curve, a, b| {
            if !forward {
                return Ok(());
            }
            forward = match curve {
                Curve::Line(start, end) => (*end - *start).dot(axis) > 0.,
                Curve::Circle { sweep, .. } => {
                    (b - a) * sweep.abs() <= std::f64::consts::PI
                        && curve.sample(a)?.1.dot(axis) >= 0.
                        && curve.sample(b)?.1.dot(axis) >= 0.
                }
                Curve::Bezier { cubic, .. } => {
                    let v = cubic.deriv();
                    let delta = (v.p1 - v.p0).dot(axis);
                    let root = delta / (delta - (v.p2 - v.p1).dot(axis));
                    let positive = |t| v.eval(t).to_vec2().dot(axis) >= 0.;
                    positive(a) && positive(b) && (!(a < root && root < b) || positive(root))
                }
                Curve::Projected(span) => span.forward(a, b, axis)?,
            };
            Ok(())
        })?;
        Ok(forward)
    }
}

// Sutherland-Hodgman in the pivot frame. The artificial sides are
// strictly outside the unit. Only real port edges can touch its ink.
fn trim(mask: &mut Option<UnitClip>, bounds: Rect, point: Point, inward: Vec2) -> Result<()> {
    let distance = |p: Point| (p - point).dot(inward);
    let mut result = BezPath::new();
    let initial;
    let source = if let Some(clip) = mask {
        &clip.0
    } else {
        initial = bounds.inflate(1., 1.).to_path(0.);
        &initial
    };
    for seg in source.segments() {
        let (a, b) = (seg.start(), seg.end());
        let (u, v) = (distance(a), distance(b));
        for p in [
            (u >= 0.).then_some(a),
            ((u >= 0.) != (v >= 0.)).then(|| a.lerp(b, u / (u - v))),
        ]
        .into_iter()
        .flatten()
        {
            if result.elements().is_empty() {
                result.move_to(p);
            } else {
                result.line_to(p);
            }
        }
    }
    if !result.elements().is_empty() {
        result.close_path();
        if !result.is_finite() {
            return Err(Error::Render(
                "non-finite pathtext port intersection".into(),
            ));
        }
        // Keep the area test local even for a far-away command pivot.
        if (kurbo::Affine::translate(-bounds.center().to_vec2()) * &result).area() == 0. {
            result = BezPath::new();
        }
    }
    *mask = Some(UnitClip(result));
    Ok(())
}
