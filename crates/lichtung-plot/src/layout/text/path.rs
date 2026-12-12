//! Index the selected line without copying its glyphs or shaping substrings.
//! A paint boundary may occur inside a connected unit. Conversely a single
//! shaped run may contribute many independently oriented clusters.

use super::{scale_design, ExactRational, ResolvedTextContent, ShapedTextRun, TextSourceSpan};
use crate::data::source::reserve_source;
use crate::layout::unicode16::reserve;
use crate::text::{PathTextMetrics, PathTextUnit};
use crate::{Error, Result};
use std::ops::Range;
use unicode_script::Script;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) glyphs: Range<usize>,
    pub(crate) span: TextSourceSpan,
    pub(crate) unit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PathPlan {
    pub(crate) metrics: PathTextMetrics,
    pub(crate) runs: Vec<Vec<Piece>>,
    pub(crate) objects: Vec<usize>,
    pub(crate) rigid: bool,
    pub(crate) split_join: bool,
}

// An unsafe boundary can mean just pair kerning in alphabetic text: the
// positioned advances already account for that. Retain contextual groups
// in joining and complex scripts, following logical (not paint) order.
fn connected(run: &ShapedTextRun, glyphs: Range<usize>) -> bool {
    !matches!(run.script, Script::Latin | Script::Greek | Script::Cyrillic)
        && run.glyphs[glyphs].iter().any(|g| g.unsafe_to_break)
}

// Selectable replay alone needs UTF-8 spans. Internal boundaries are
// monotone buffer clusters; outer boundaries include skipped controls.
fn logical_spans(run: &ShapedTextRun, pieces: &mut [Piece], rtl: bool) {
    for piece in pieces {
        let range = &piece.glyphs;
        if rtl {
            if range.end < run.glyphs.len() {
                piece.span.start_byte = run.glyphs[range.end - 1].cluster;
            }
            if range.start > 0 {
                piece.span.end_byte = run.glyphs[range.start - 1].cluster;
            }
        } else {
            if range.start > 0 {
                piece.span.start_byte = run.glyphs[range.start].cluster;
            }
            if range.end < run.glyphs.len() {
                piece.span.end_byte = run.glyphs[range.end].cluster;
            }
        }
    }
}

impl PathPlan {
    pub(crate) fn new(
        text: &ResolvedTextContent,
        metrics: PathTextMetrics,
        mut place: impl FnMut(f64, f64) -> Result<PathTextUnit>,
    ) -> Result<Self> {
        let line = &text.lines[0];
        let mut plan = Self {
            metrics,
            runs: Vec::new(),
            objects: Vec::new(),
            rigid: true,
            split_join: false,
        };
        reserve_source(&mut plan.runs, line.runs.len())?;
        reserve_source(&mut plan.objects, line.objects.len())?;
        let mut objects = line.objects.iter().peekable();
        let mut ends = Vec::new();
        let mut pen = ExactRational::ZERO;
        let mut previous = None;
        for i in 0..=line.runs.len() {
            while let Some(object) = objects.next_if(|o| o.before_run == i) {
                previous = None;
                plan.objects.push(ends.len());
                pen = pen.add(&object.advance, "pathtext box advance")?;
                reserve(&mut ends, 1)?;
                ends.push(pen.nearest_even_i64("pathtext box end")?);
            }
            let Some(run) = line.runs.get(i) else { break };
            let mut pieces: Vec<Piece> = Vec::new();
            let rtl = !run.bidi_level.is_multiple_of(2);
            let mut first = 0;
            for cluster in run.glyphs.chunk_by(|a, b| a.cluster == b.cluster) {
                crate::operation::check()?;
                let end = first + cluster.len();
                let unsafe_start = connected(run, first..end);
                let join = previous.is_some_and(|(level, unsafe_prev)| {
                    level == run.bidi_level && if rtl { unsafe_prev } else { unsafe_start }
                });
                previous = Some((run.bidi_level, unsafe_start));
                // Accumulate exact advances before rounding each absolute
                // boundary. Neither offsets nor ink bearings advance the pen.
                let design = cluster.iter().map(|g| i64::from(g.design_x_advance)).sum();
                let advance = scale_design(
                    design,
                    run.scale(text.style.font_size.into()),
                    run.units_per_em,
                )?;
                pen = pen.add(&advance, "pathtext cluster advance")?;
                let x = pen.nearest_even_i64("pathtext cluster end")?;
                if join {
                    *ends.last_mut().expect("preceding cluster") = x;
                } else {
                    reserve(&mut ends, 1)?;
                    ends.push(x);
                }
                if join && first > 0 {
                    pieces.last_mut().expect("preceding piece").glyphs.end = end;
                } else {
                    plan.split_join |= join;
                    reserve(&mut pieces, 1)?;
                    pieces.push(Piece {
                        glyphs: first..end,
                        unit: ends.len() - 1,
                        span: run.source_span,
                    });
                }
                first = end;
            }
            logical_spans(run, &mut pieces, rtl);
            plan.runs.push(pieces);
        }
        if ends.last().copied() != Some(line.logical_advance_quanta) {
            return Err(Error::Render(
                "pathtext requires a nonempty shaped line with a resolved advance".into(),
            ));
        }
        reserve_source(&mut plan.metrics.units, ends.len())?;
        let mut start = 0;
        for end in ends {
            if end < start {
                return Err(Error::Render(
                    "pathtext cannot station a negative cluster advance".into(),
                ));
            }
            #[expect(clippy::cast_precision_loss, reason = "selected absolute CSS quanta")]
            let unit = place(start as f64 / 1024., end as f64 / 1024.)?;
            plan.metrics.units.push(unit);
            start = end;
        }
        Ok(plan)
    }

    /// Unclipped top-down paint boxes relative to the command pivot.
    pub(crate) fn visit_ink(
        &self,
        text: &ResolvedTextContent,
        mut visit: impl FnMut(kurbo::Rect) -> Result<()>,
    ) -> Result<()> {
        let line = &text.lines[0];
        line.visit_ink(text.style.paint, Some(self), |id, ink| {
            #[expect(clippy::cast_precision_loss, reason = "selected CSS quanta")]
            let px = |v: i64| v as f64 / 1024.;
            let rect = kurbo::Rect::new(px(ink.left), -px(ink.top), px(ink.right), -px(ink.bottom));
            visit(self.metrics.units[id].transform().transform_rect_bbox(rect))
        })
    }
}
