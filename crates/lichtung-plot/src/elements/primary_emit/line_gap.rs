//! Map route cuts back to the original scientific drawing operations.
//! Vertex identity survives changes of paint, coincident visits and
//! quantization. Only the fractional position is interpolated at paint.
use super::{
    CanonicalSvgPaint, CanonicalSvgStroke, LocalEditRecord, Path2D, PrimaryOverrideBackend,
};
use crate::render::ink::polyline::{self, Site};
use crate::{Error, Result};
use std::{collections::HashMap, ops::Range};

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
            || !matches!(stroke.paint, CanonicalSvgPaint::Solid(_))
            || edit.path_effects.as_ref().is_some_and(|v| !v.is_empty())
        {
            return Err(Error::Render("scientific pathtext gap requires solid-color strokes without gap paint or path effects".into()));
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
        let path = if edit.is_empty() {
            path
        } else {
            use crate::elements::path::fmt_coord;
            vector = path.map_affine(|(x, y)| (fmt_coord(x), fmt_coord(y)));
            &vector
        };
        polyline::outline(path, stroke, &self.0)
    }
}
