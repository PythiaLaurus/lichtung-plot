//! Keep one paint operation for a compound stroke. Most cuts can still
//! use a native stroke; only mixed end caps require an expanded fill.
use super::{
    stroked, CanonicalSvgStroke, FillRule, LineCap, Path2D, PathCommand, PreparedShape, Route,
    ScatterPointMeta, Source,
};
use crate::elements::path::fmt_coord;
use crate::render::ink;
use crate::Result;
use kurbo::BezPath;

#[derive(Default)]
struct Retained {
    center: Path2D,
    // One entry per actual MoveTo, in paint order.
    caps: Vec<[LineCap; 2]>,
}

impl Retained {
    fn original(&mut self, commands: &[PathCommand], cap: LineCap) -> Result<()> {
        for &command in commands {
            crate::operation::check()?;
            if matches!(command, PathCommand::MoveTo(..)) {
                self.caps.push([cap; 2]);
            }
            self.center.push_projected(command)?;
        }
        Ok(())
    }

    fn span(&mut self, center: &BezPath, cap: LineCap, original: [bool; 2]) {
        if !center.is_empty() {
            self.center.extend_bez(center);
            self.caps
                .push(original.map(|keep| if keep { cap } else { LineCap::Butt }));
        }
    }

    fn finish(
        self,
        stroke: &CanonicalSvgStroke,
        member: Option<&ScatterPointMeta>,
    ) -> Result<Option<PreparedShape>> {
        let Some(&[cap, _]) = self.caps.first() else {
            return Ok(None);
        };
        if self.caps.iter().all(|pair| *pair == [cap; 2]) {
            let mut st = stroke.clone();
            st.cap = cap;
            return Ok(Some(stroked(&st, self.center, st.dashoffset, None, member)));
        }
        // Expand on the actual vector operand. In particular, the
        // direction at an original square end uses the printed controls.
        let center = self
            .center
            .map_affine(|(x, y)| (fmt_coord(x), fmt_coord(y)))
            .to_kurbo();
        let mut outline = Path2D::new();
        for (span, [start, end]) in center.subpaths().zip(self.caps) {
            crate::operation::checkpoint()?;
            if span.len() > 1 {
                ink::append_span(&mut outline, span, stroke, start, end)?;
            }
        }
        Ok((!outline.is_empty()).then(|| PreparedShape {
            path_css: outline,
            base_fill: Some(stroke.paint.clone()),
            base_stroke: None,
            fill_rule: FillRule::NonZero,
            member: member.cloned(),
        }))
    }
}

impl Route<'_> {
    pub(super) fn solid(
        &self,
        stroke: &CanonicalSvgStroke,
        member: Option<&ScatterPointMeta>,
    ) -> Result<Option<PreparedShape>> {
        let commands = self.path.commands();
        let mut out = Retained::default();
        let mut untouched = 0;
        let mut center = BezPath::new();
        for travel in &self.pens {
            crate::operation::check()?;
            let run = match &travel.source {
                Source::Whole(_) => None,
                Source::Run(run) => Some(run),
            };
            let window = run.filter(|r| r.reserved());
            if window.is_none() && travel.holes.is_empty() {
                continue;
            }
            // Walk the actual command ranges, including zero-length
            // contours absent from the visible placement index.
            out.original(&commands[untouched..travel.ink.start], stroke.cap)?;
            untouched = travel.ink.end;
            if let Some(run) = window {
                run.visit_retained(commands, |span, ends| out.span(span, stroke.cap, ends))?;
                continue;
            }
            let (_, part) = travel.baseline.as_ref().expect("reserved contour");
            let end = part.length();
            let closed = part.is_closed();
            // A closed residual passes the old seam with one real join.
            let mut cursor = if closed {
                travel.holes.last().expect("reserved").1
            } else {
                0.
            };
            let tail = (!closed).then_some((end, end));
            for (index, &(a, b)) in travel.holes.iter().chain(&tail).enumerate() {
                crate::operation::check()?;
                if closed || cursor < a {
                    center.truncate(0);
                    part.append_stroke(&mut center, cursor, a, run.map(|r| (r, commands)))?;
                    out.span(
                        &center,
                        stroke.cap,
                        [!closed && index == 0, index == travel.holes.len()],
                    );
                }
                cursor = b;
            }
        }
        out.original(&commands[untouched..], stroke.cap)?;
        out.finish(stroke, member)
    }
}
