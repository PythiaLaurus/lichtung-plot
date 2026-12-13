//! Join the panel and ink windows by source occurrence, before either is
//! measured. In particular, a figure-clipped arm may have several pens.
use super::super::{ink, Part};
use super::{push, viewport, CurveMap, Piece, Run, Runs};
use crate::{Error, Result};
use std::{ops::Range, rc::Rc};

// Apply the two independent windows to the same source piece. If the
// rectangles coincide, even a mixed nonlinear intersection is solved once.
pub(super) fn split(
    pieces: Vec<Piece>,
    figure: &viewport::Panel<'_>,
    visible: &mut Runs,
) -> Result<Vec<Piece>> {
    let panel = viewport::Panel {
        ink: false,
        ..*figure
    };
    let f = panel.frame;
    let same = f.panel_left == 0.
        && f.panel_top == 0.
        && f.panel_width.to_bits() == f.figure_width.to_bits()
        && f.panel_height.to_bits() == f.figure_height.to_bits();
    let mut ink = Vec::new();
    let mut local = Vec::new();
    for piece in pieces {
        let first = local.len();
        panel.clip(&piece, &mut local)?;
        if !piece.unbounded() {
            push(&mut ink, piece)?;
        } else if same {
            for child in &local[first..] {
                push(&mut ink, child.clone())?;
            }
        } else {
            figure.clip(&piece, &mut ink)?;
        }
    }
    visible.connect(local)?;
    Ok(ink)
}

/// After recording a panel run, ask whether any label needs another.
/// Ink still consumes the complete source, even when this returns false.
pub(in super::super::super) type Demand<'a> = dyn FnMut(&mut Windows, usize) -> Result<bool> + 'a;

#[derive(Default)]
pub(in super::super::super) struct Windows {
    parts: Vec<Window>,
    pens: usize,
}

struct Window {
    pen: usize,
    run: Run,
    branch: Rc<CurveMap>,
    links: Vec<Link>,
    measured: Option<Part>,
    holes: Vec<(f64, f64)>,
}

struct Link {
    parent: usize,
    original: Range<super::Cut>,
    stations: Range<f64>,
    cells: Vec<(f64, [f64; 2])>,
}

fn mismatch() -> Error {
    Error::Render("cannot associate visible_only source interval with one native pen".into())
}

impl Windows {
    pub(super) fn count(&self) -> usize {
        self.parts.len()
    }

    pub(super) fn record(
        &mut self,
        ink: &[Run],
        visible: Vec<Run>,
        count: usize,
        contour: usize,
        panel: &super::viewport::Panel<'_>,
        more: &mut Demand<'_>,
    ) -> Result<bool> {
        let mut origins = Vec::new();
        origins
            .try_reserve(count)
            .map_err(|_| Error::Render("panel index allocation failed".into()))?;
        origins.resize_with(count, Vec::new);
        for (pen, run) in ink.iter().enumerate() {
            for (ordinal, piece) in run.pieces.iter().enumerate() {
                crate::operation::check()?;
                push(
                    &mut origins[piece.occurrence],
                    (self.pens + pen, ordinal, &piece.span),
                )?;
            }
        }
        self.pens += ink.len();
        for mut run in visible {
            run.contour = contour;
            let mut owner = None;
            let mut links = Vec::new();
            for piece in &run.pieces {
                crate::operation::check()?;
                let &(pen, parent, span) = origins[piece.occurrence]
                    .iter()
                    .find(|(_, _, span)| {
                        span.start.t <= piece.span.start.t && span.end.t >= piece.span.end.t
                    })
                    .ok_or_else(mismatch)?;
                if owner.replace(pen).is_some_and(|prev| prev != pen) {
                    return Err(mismatch());
                }
                push(
                    &mut links,
                    Link {
                        parent,
                        original: span.clone(),
                        stations: 0. ..0.,
                        cells: Vec::new(),
                    },
                )?;
            }
            let branch = run.branch(panel.tf, panel.frame, panel.map)?;
            push(
                &mut self.parts,
                Window {
                    pen: owner.ok_or_else(mismatch)?,
                    run,
                    branch,
                    links,
                    measured: None,
                    holes: Vec::new(),
                },
            )?;
            if !more(self, self.parts.len() - 1)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(in super::super::super) fn select(
        &mut self,
        ordinal: usize,
    ) -> Result<(&mut Vec<(f64, f64)>, &mut Part)> {
        let count = self.parts.len();
        let Some(w) = self.parts.get_mut(ordinal) else {
            return Err(Error::Render(
                format!(
                "missing pathtext part; {count} continuous parts after visible_only panel clipping"
            )
                .into(),
            ));
        };
        let part = match &mut w.measured {
            Some(part) => part,
            slot @ None => {
                let mut part = Part {
                    source_contour: w.run.contour,
                    closed: w.run.closed,
                    ..Part::default()
                };
                for (p, link) in w.run.pieces.iter().zip(&mut w.links) {
                    crate::operation::check()?;
                    let start = part.length;
                    p.traces(&w.branch, |trace| {
                        trace.measure(&mut part)?;
                        if let Some(span) = trace.cell.span {
                            push(&mut link.cells, (part.length, span))?;
                        }
                        Ok(())
                    })
                    .map_err(|e| e.with_prefix(&format!("source contour {}", w.run.contour)))?;
                    link.stations = start..part.length;
                }
                slot.insert(part.finish()?)
            }
        };
        Ok((&mut w.holes, part))
    }

    pub(in super::super::super) fn distribute<'a>(
        &self,
        pens: impl Iterator<Item = &'a mut ink::Run>,
    ) -> Result<()> {
        let mut pens: Vec<_> = pens.collect();
        for (i, w) in self.parts.iter().enumerate() {
            if !w.holes.is_empty() {
                w.distribute(pens[w.pen])
                    .map_err(|e| e.with_prefix(&format!("visible_only part {i}")))?;
            }
        }
        Ok(())
    }
}

impl Window {
    fn distribute(&self, pen: &mut ink::Run) -> Result<()> {
        let part = self.measured.as_ref().expect("reserved part");
        for &(a, b) in &self.holes {
            crate::operation::check()?;
            let site = |s: f64, upper: bool| {
                let i = self
                    .links
                    .partition_point(|p| {
                        if upper {
                            p.stations.end < s
                        } else {
                            p.stations.end <= s
                        }
                    })
                    .min(self.links.len() - 1);
                let link = &self.links[i];
                let piece = &self.run.pieces[i];
                let span = &link.original;
                let t = if s <= link.stations.start {
                    Some(piece.span.start.t)
                } else if s >= link.stations.end {
                    Some(piece.span.end.t)
                } else if matches!(
                    part.edges[part.edge_at(s)].curve,
                    super::super::Curve::Line(..)
                ) {
                    None
                } else {
                    // The trace parameter belongs to its smooth cell,
                    // not necessarily the entire clipped command.
                    let [lo, hi] = link
                        .cells
                        .iter()
                        .find(|(end, _)| s <= *end)
                        .map_or([piece.span.start.t, piece.span.end.t], |(_, span)| *span);
                    let u = part.trace_parameter(s)?;
                    Some(if u >= 1. { hi } else { lo + u * (hi - lo) })
                };
                let domain = [span.start.t, span.end.t];
                pen.site(link.parent, part, s, t, domain, || {
                    // Only collinear polynomials may discard their
                    // original speed. Anchor at this pass's exact start.
                    let mut prefix = Part::default();
                    if piece.span.start.t > span.start.t {
                        let before = super::Piece {
                            span: span.start..piece.span.start,
                            ..*piece
                        };
                        before.traces(&self.branch, |trace| trace.measure(&mut prefix))?;
                    }
                    Ok(prefix.length + (s - link.stations.start))
                })
            };
            let start = site(a, false)?;
            let end = site(b, true)?;
            pen.reserve(start, end)?;
        }
        Ok(())
    }
}
