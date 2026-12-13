//! Map route cuts back to the original scientific drawing operations.
//! Vertex identity survives changes of paint, coincident visits and
//! quantization. Only the fractional position is interpolated at paint.
mod dash;

use super::{
    CanonicalSvgPaint, CanonicalSvgStroke, LineCap, LineJoin, LocalEditRecord, Path2D,
    PrimaryOverrideBackend,
};
use crate::elements::PathCommand;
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
}

struct Pen<'a> {
    path: &'a Path2D,
    width: f64,
    out: Path2D,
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
        if stroke.gap_paint.is_some()
            || stroke.cap != LineCap::Round
            || stroke.join != LineJoin::Round
            || !matches!(stroke.paint, CanonicalSvgPaint::Solid(_))
            || edit.path_effects.as_ref().is_some_and(|v| !v.is_empty())
        {
            return Err(Error::Render("scientific pathtext gap requires round solid-color strokes without gap paint or path effects".into()));
        }
        let last = (path.commands().len() - 1, 0.);
        if stroke.width == 0.
            || matches!(&self.0[..],[hole] if hole.start==(0,0.) && hole.end==last)
        {
            return Ok(Path2D::new());
        }

        // A wrapped line uses the SVG vector operand, not the fixed-point
        // polyline. Quantize its edited vertices exactly as to_svg_d does.
        let vector;
        let path = if stroke.dasharray.is_some() && !edit.is_empty() {
            use crate::elements::path::fmt_coord;
            vector = path.map_affine(|(x, y)| (fmt_coord(x), fmt_coord(y)));
            &vector
        } else {
            path
        };
        let mut pen = Pen {
            path,
            width: stroke.width,
            out: Path2D::new(),
        };
        if let Some(array) = stroke.dasharray.as_deref() {
            dash::paint(&mut pen, array, stroke.dashoffset, &self.0)?;
        } else {
            pen.retain((0, 0.)..last, &self.0)?;
        }
        Ok(pen.out)
    }
}

impl Pen<'_> {
    fn point(&self, i: usize) -> Point {
        match self.path.commands()[i] {
            PathCommand::MoveTo(x, y) | PathCommand::LineTo(x, y) => Point::new(x, y),
            _ => unreachable!("scientific line vertex"),
        }
    }

    fn sample(&self, (i, t): Site) -> Point {
        if t == 0. {
            self.point(i)
        } else {
            self.point(i).lerp(self.point(i + 1), t)
        }
    }

    // A shared endpoint is a cut, too. Do not add a projecting cap when
    // a label ends exactly at an original on transition (or vice versa).
    fn retain(&mut self, on: Range<Site>, cuts: &[Range<Site>]) -> Result<()> {
        let mut from = on.start;
        let mut start_cap = Cap::Round;
        for hole in cuts.iter().take_while(|h| h.start <= on.end) {
            crate::operation::check()?;
            if from < hole.start {
                self.span(from, hole.start, start_cap, Cap::Butt)?;
            }
            from = hole.end;
            start_cap = Cap::Butt;
            if from >= on.end {
                return Ok(());
            }
        }
        if from < on.end {
            self.span(from, on.end, start_cap, Cap::Round)?;
        }
        Ok(())
    }

    fn span(&mut self, from: Site, to: Site, start_cap: Cap, end_cap: Cap) -> Result<()> {
        let mut center = BezPath::new();
        center.move_to(self.sample(from));
        for i in from.0 + 1..to.0 + usize::from(to.1 > 0.) {
            crate::operation::checkpoint()?;
            center.line_to(self.point(i));
        }
        center.line_to(self.sample(to));
        let pen = Stroke::new(self.width)
            .with_join(Join::Round)
            .with_start_cap(start_cap)
            .with_end_cap(end_cap);
        let ink = kurbo::stroke(center, &pen, &kurbo::StrokeOpts::default(), 0.0001);
        if ink.is_empty() || !ink.is_finite() {
            return Err(Error::Render(
                "scientific pathtext gap loses retained stroke precision".into(),
            ));
        }
        self.out.extend_bez(&ink);
        Ok(())
    }
}
