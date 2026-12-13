//! Map route cuts back to the original scientific drawing operations.
//! Vertex identity survives changes of paint, coincident visits and
//! quantization. Only the fractional position is interpolated at paint.
use super::{
    CanonicalSvgStroke, CanonicalVectorPath, FillRule, LocalEditRecord, Path2D,
    PrimaryOverrideBackend,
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
    /// A single nonzero fill per original paint keeps translucent
    /// self-crossings single-painted, with independently capped ends.
    pub(super) fn outlines(
        &self,
        path: &Path2D,
        stroke: &CanonicalSvgStroke,
        edit: &LocalEditRecord,
    ) -> Result<Vec<CanonicalVectorPath>> {
        if edit.path_effects.as_ref().is_some_and(|v| !v.is_empty()) {
            return Err(Error::Render(
                "scientific pathtext gap does not support carrier path effects".into(),
            ));
        }
        let last = (path.commands().len() - 1, 0.);
        let covered = matches!(&self.0[..],[hole] if hole.start==(0,0.) && hole.end==last);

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
        let mut paths = Vec::new();
        stroke.visit_gap_pens(path, |pen| {
            if !covered {
                let outline = polyline::outline(path, pen, &self.0)?;
                if !outline.is_empty() {
                    paths.push(CanonicalVectorPath {
                        svg_d: outline.to_svg_d(),
                        fill: Some(pen.paint.clone()),
                        fill_rule: FillRule::NonZero,
                        stroke: None,
                    });
                }
            }
            Ok(())
        })?;
        Ok(paths)
    }
}
