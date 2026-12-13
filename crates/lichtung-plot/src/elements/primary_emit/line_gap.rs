//! Map route cuts back to the original scientific drawing operations.
//! Vertex identity survives changes of paint, coincident visits and
//! quantization. Only the fractional position is interpolated at paint.
use super::{
    line_style_to_canonical, CanonicalLineStyle, CanonicalSvgPaint, CanonicalSvgStroke, FillRule,
    GeometryKind, LineCap, LineJoin, LinePattern, LineStyle, LocalEditRecord, Path2D, Point2D,
    PrimaryOverrideBackend,
};
use crate::elements::PathCommand;
use crate::render::primitives::{self, PathKind};
use crate::{Error, Result};
use kurbo::{BezPath, Cap, Join, Point, Stroke};
use std::{collections::HashMap, ops::Range};

type Site = (usize, f64);

#[derive(Clone, Debug, Default)]
pub(crate) struct LineGaps(HashMap<usize, Gap>);

#[derive(Clone, Debug)]
pub(super) struct Gap(Vec<Range<Site>>);

impl LineGaps {
    pub(crate) fn reserve(
        &mut self,
        operations: &[(usize, Range<usize>)],
        cuts: &[Range<Site>],
    ) -> Result<()> {
        // Closed intersection: when a hole begins at a change of style,
        // the preceding operation must also lose its projecting round cap.
        let mut rest = cuts;
        for (index, range) in operations {
            crate::operation::check()?;
            let first = (range.start, 0.);
            let last = (range.end - 1, 0.);
            while rest.first().is_some_and(|hole| hole.end < first) {
                rest = &rest[1..];
            }
            let mut local = Vec::new();
            for hole in rest.iter().take_while(|h| h.start <= last) {
                crate::operation::check()?;
                let site = |p: Site| {
                    let (vertex, t) = if p < first {
                        first
                    } else if p > last {
                        last
                    } else {
                        p
                    };
                    (vertex - range.start, t)
                };
                local.push(site(hole.start)..site(hole.end));
            }
            if !local.is_empty() {
                self.0.insert(*index, Gap(local));
            }
        }
        Ok(())
    }
}

impl PrimaryOverrideBackend<'_> {
    pub(super) fn connector_gap(&self) -> Option<&Gap> {
        self.line_gaps?.0.get(&self.current_tag()?.connector?)
    }

    /// Match the unwrapped draw_line backend, including validation,
    /// rounding *before* Y inversion and the canonical stroke width.
    pub(super) fn emit_gapped_line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<()> {
        let canonical = CanonicalLineStyle::new(style)?;
        if !matches!(canonical.pattern, LinePattern::Solid) {
            return Err(unsupported());
        }
        let pts = primitives::path(points, PathKind::Line, self.ctx.root_size.1, None)?;
        let path = Path2D::from_points(
            pts.iter().map(|p| {
                let p = p.value();
                (p.x, p.y)
            }),
            false,
        )?;
        let mut stroke = line_style_to_canonical(style);
        stroke.width = canonical.width.value();
        let kind = if points.len() == 2 {
            GeometryKind::Segment
        } else {
            GeometryKind::Line
        };
        self.emit_vector_with_wrappers(
            path,
            None,
            FillRule::NonZero,
            Some(stroke),
            &LocalEditRecord::default(),
            kind,
        )
    }
}

fn unsupported() -> Error {
    Error::Render(
        "scientific pathtext gap requires solid round strokes without dashes or path effects"
            .into(),
    )
}

impl Gap {
    /// A single nonzero fill per original operation keeps translucent
    /// self-crossings single-painted, with independently capped ends.
    pub(super) fn outline(
        &self,
        path: &Path2D,
        stroke: &CanonicalSvgStroke,
        edit: &LocalEditRecord,
    ) -> Result<Path2D> {
        if stroke.dasharray.is_some()
            || stroke.gap_paint.is_some()
            || stroke.cap != LineCap::Round
            || stroke.join != LineJoin::Round
            || !matches!(stroke.paint, CanonicalSvgPaint::Solid(_))
            || edit.path_effects.as_ref().is_some_and(|v| !v.is_empty())
        {
            return Err(unsupported());
        }
        let mut out = Path2D::new();
        if stroke.width == 0. {
            return Ok(out);
        }
        let point = |i| match path.commands()[i] {
            PathCommand::MoveTo(x, y) | PathCommand::LineTo(x, y) => Point::new(x, y),
            _ => unreachable!("scientific line vertex"),
        };
        let sample = |(i, t): Site| {
            if t == 0. {
                point(i)
            } else {
                point(i).lerp(point(i + 1), t)
            }
        };
        let last = (path.commands().len() - 1, 0.);
        let mut from = (0, 0.);
        let mut start_cap = Cap::Round;
        for (i, cut) in self.0.iter().chain(&[last..last]).enumerate() {
            crate::operation::check()?;
            if from < cut.start {
                let to = cut.start;
                let mut center = BezPath::new();
                center.move_to(sample(from));
                for i in from.0 + 1..to.0 + usize::from(to.1 > 0.) {
                    crate::operation::checkpoint()?;
                    center.line_to(point(i));
                }
                center.line_to(sample(to));
                let end_cap = if i == self.0.len() {
                    Cap::Round
                } else {
                    Cap::Butt
                };
                let pen = Stroke::new(stroke.width)
                    .with_join(Join::Round)
                    .with_start_cap(start_cap)
                    .with_end_cap(end_cap);
                let ink = kurbo::stroke(center, &pen, &kurbo::StrokeOpts::default(), 0.0001);
                if ink.is_empty() || !ink.is_finite() {
                    return Err(Error::Render(
                        "scientific pathtext gap loses retained stroke precision".into(),
                    ));
                }
                out.extend_bez(&ink);
            }
            from = cut.end;
            start_cap = Cap::Butt;
        }
        Ok(out)
    }
}
