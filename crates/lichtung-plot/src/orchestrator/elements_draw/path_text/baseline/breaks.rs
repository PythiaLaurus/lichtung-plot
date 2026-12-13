//! Select continuous source runs before mapping any control point to CSS.
//! A run stays in one rectangle of the two piecewise axis maps.

mod crossings;
mod symlog;
mod viewport;
mod windows;
pub(in super::super) use windows::Windows;

use super::{projected, CurveMap, FrameContext, Source, Transform2D};
use crate::coordinates::space::curve::{BranchInput, CurveBranch};
use crate::coordinates::{AxisInterval, AxisScale};
use crate::elements::{AngleUnit, ArcEnd, ArcSegment};
use crate::{Error, Result};
use crossings::{Axis, Cut};
use kurbo::ParamCurve;
use num_bigint::Sign;
use projected::{Branch, Cell};
use std::ops::Range;
use std::rc::Rc;

fn push<T>(target: &mut Vec<T>, value: T) -> Result<()> {
    target
        .try_reserve(1)
        .map_err(|_| Error::Render("pathtext break allocation failed".into()))?;
    target.push(value);
    Ok(())
}

struct Boundaries<'a> {
    axes: [Axis; 2],
    negative: [bool; 2],
    gaps: [&'a [AxisInterval]; 2],
    scales: &'a [AxisScale; 2],
}

fn open_domain(s: &AxisScale) -> bool {
    matches!(
        s,
        AxisScale::Log10 | AxisScale::Log { .. } | AxisScale::Logit
    )
}

fn axes(map: &CurveMap) -> Result<[Axis; 2]> {
    arm_axes(map, map.negative)
}

fn arm_axes(map: &CurveMap, negative: [bool; 2]) -> Result<[Axis; 2]> {
    let [a, b, c, d, x, y] = map.before.coeffs();
    let mut rows = Axis::pair(
        [[a, c, x], [b, d, y]],
        [map.conversion(0), map.conversion(1)],
    )?;
    for (i, row) in rows.iter_mut().enumerate() {
        row.reciprocal = map.reciprocal(i).map(|c| (c, negative[i]));
    }
    Ok(rows)
}

impl Boundaries<'_> {
    // For each open strip, membership toggles at every odd crossing of
    // either edge. Union the removed intervals before taking the complement.
    fn hidden(&self, source: Source) -> Result<Vec<Range<Cut>>> {
        let mut hidden = Vec::new();
        let mut cuts = Vec::new();
        for (i, (axis, gaps)) in self.axes.iter().zip(self.gaps).enumerate() {
            if let Some((_, negative)) = axis.reciprocal {
                let keep = if negative { Sign::Minus } else { Sign::Plus };
                axis.exclude(i, source, crossings::POLE, keep, true, &mut hidden)?;
            }
            if open_domain(&self.scales[i]) {
                axis.exclude(i, source, 0., Sign::Plus, true, &mut hidden)?;
                if matches!(self.scales[i], AxisScale::Logit) {
                    axis.exclude(i, source, 1., Sign::Minus, true, &mut hidden)?;
                }
            }
            for gap in gaps {
                crate::operation::checkpoint()?;
                cuts.clear();
                let lower = axis.crossings(i, source, gap.lower(), &mut cuts)?;
                let upper = axis.crossings(i, source, gap.upper(), &mut cuts)?;
                let mut inside = lower == Sign::Plus && upper == Sign::Minus;
                cuts.sort_unstable_by(|a, b| a.t.total_cmp(&b.t));
                let mut start = Cut::at(0.);
                for &end in &cuts {
                    if end.t <= start.t
                        || (start.t > 0. && end.t - start.t <= start.radius + end.radius)
                    {
                        return Err(crossings::unresolved());
                    }
                    if inside {
                        push(&mut hidden, start..end)?;
                    }
                    start = end;
                    inside = !inside;
                }
                if inside {
                    push(&mut hidden, start..Cut::at(1.))?;
                }
            }
        }
        Ok(hidden)
    }
}

// Union first. If an open break and a pole share a limit the pole
// wins, including when the excluded set consists of that one point.
fn retained(source: Source, axes: &[Axis], mut hidden: Vec<Range<Cut>>) -> Result<Vec<Range<Cut>>> {
    hidden.sort_unstable_by(|a, b| a.start.t.total_cmp(&b.start.t));
    let mut kept = Vec::new();
    let mut start = Cut::at(0.);
    let mut ranges = hidden.into_iter().peekable();
    while let Some(mut gap) = ranges.next() {
        crate::operation::check()?;
        while let Some(next) = ranges.peek() {
            crate::operation::check()?;
            if gap.end.compare(next.start, source, axes)?.is_lt() {
                break;
            }
            if next.start.singular && gap.start.compare(next.start, source, axes)?.is_eq() {
                gap.start = next.start;
            }
            let order = gap.end.compare(next.end, source, axes)?;
            if order.is_lt() || order.is_eq() && next.end.singular {
                gap.end = next.end;
            }
            ranges.next();
        }
        if start.t < gap.start.t {
            push(&mut kept, start..gap.start)?;
        }
        start = gap.end;
    }
    if start.t < 1. {
        push(&mut kept, start..Cut::at(1.))?;
    }
    Ok(kept)
}

#[derive(Clone)]
pub(super) struct Piece {
    pub command: usize,
    // Assigned before figure clipping. Distinguishes even a connector
    // and its arc sharing the same source command and local parameter.
    occurrence: usize,
    negative: [bool; 2],
    source: Source,
    span: Range<Cut>,
}

impl Piece {
    pub(super) fn whole(source: Source, command: usize) -> Self {
        Self {
            command,
            occurrence: 0,
            negative: [false; 2],
            source,
            span: Cut::at(0.)..Cut::at(1.),
        }
    }

    pub(super) fn visit(
        &self,
        map: &Rc<CurveMap>,
        mut visit: impl FnMut(Source, Cell) -> Result<()>,
    ) -> Result<()> {
        if self.source.empty() {
            return Ok(());
        }
        let symlog = map
            .scales
            .iter()
            .any(|s| matches!(s, AxisScale::SymLog { .. }));
        let mut dispatch = |piece: &Self| {
            if symlog {
                piece.smooth(map, &mut visit)
            } else {
                piece.restrict(map, |s| visit(s, Cell::WHOLE))
            }
        };
        // Remove parameter-only stops before finding thresholds. For a
        // clipped command keep the original parameter until its break
        // edges and threshold crossings have been compared exactly.
        if self.span.start.t <= 0.
            && self.span.end.t >= 1.
            && !map.affine()
            && projected::traverse_lines(self.source, 0.0..1.0, |line| {
                dispatch(&Self {
                    negative: self.negative,
                    ..Self::whole(line, self.command)
                })
            })?
        {
            return Ok(());
        }
        dispatch(self)
    }

    fn restrict(
        &self,
        map: &Rc<CurveMap>,
        mut visit: impl FnMut(Source) -> Result<()>,
    ) -> Result<()> {
        let (lo, hi) = (self.span.start.t, self.span.end.t);
        if lo <= 0. && hi >= 1. {
            return visit(self.source);
        }
        for cut in [self.span.start, self.span.end] {
            if cut.t > 0. && cut.t < 1. {
                projected::check_cut(
                    self.source,
                    map,
                    self.command,
                    cut.t,
                    cut.radius,
                    cut.point(self.source),
                )?;
            }
        }
        if projected::traverse_lines(self.source, lo..hi, &mut visit)? {
            return Ok(());
        }
        let clipped = match self.source {
            Source::Line(..) => Source::Line(
                self.span.start.point(self.source),
                self.span.end.point(self.source),
            ),
            Source::Quad(q) => Source::Quad(q.subsegment(lo..hi)),
            Source::Cubic(c) => Source::Cubic(c.subsegment(lo..hi)),
            Source::Arc(s) => Source::Arc(ArcSegment::new(
                s.center(),
                s.radius(),
                s.start_radians() + lo * s.sweep_radians(),
                ArcEnd::Sweep((hi - lo) * s.sweep_radians()),
                AngleUnit::Radian,
            )?),
        };
        if clipped.empty() {
            return Err(crossings::unresolved());
        }
        visit(clipped)
    }

    pub(super) fn locate(&self, e: Error) -> Error {
        e.with_prefix(&format!(
            "command {} source t={}..{}",
            self.command, self.span.start.t, self.span.end.t
        ))
    }
}

#[derive(Default)]
pub(super) struct Run {
    pieces: Vec<Piece>,
    pub closed: bool,
    pub contour: usize,
}

impl Run {
    pub(super) fn reparameterized(&self, i: usize, trace: &projected::Trace) -> bool {
        matches!(trace.source, Source::Line(..))
            && !matches!(self.pieces[i].source, Source::Line(..))
    }

    // A connector starts with one MoveTo. A break edge or viewport cut
    // is never a replacement for either declared endpoint.
    pub(super) fn connector_ends(&self, commands: usize) -> (bool, bool) {
        (
            self.pieces
                .first()
                .is_some_and(|p| p.command == 1 && p.span.start.t == 0.),
            self.pieces
                .last()
                .is_some_and(|p| p.command + 1 == commands && p.span.end.t >= 1.),
        )
    }

    fn require_finite(&self, map: &CurveMap) -> Result<()> {
        for piece in &self.pieces {
            crate::operation::check()?;
            for cut in [piece.span.start, piece.span.end] {
                if cut.singular {
                    let (i, level) = cut.edge.expect("domain edge");
                    let axis = ["x", "y"][i];
                    let boundary = if level.is_infinite() {
                        format!("reciprocal inverse pole on secondary {axis}=0")
                    } else {
                        format!(
                            "{} domain endpoint on {axis}={level}",
                            map.scales[i].kind_name()
                        )
                    };
                    let why = format!(
                        "unbounded {boundary} at t={}; cannot measure full pathtext part",
                        cut.t
                    );
                    return Err(piece
                        .locate(Error::Render(why.into()))
                        .with_prefix(&format!("source contour {}", self.contour)));
                }
            }
        }
        Ok(())
    }

    /// Topology establishes one branch for the entire run. Both ink and
    /// labels restrict the same commands before applying that branch.
    fn branch(
        &self,
        tf: &Transform2D,
        frame: &FrameContext<'_>,
        map: &CurveMap,
    ) -> Result<Rc<CurveMap>> {
        self.require_finite(map)?;
        let first = self.pieces.first().ok_or_else(super::direction_error)?;
        tf.curve_map(frame, Some(first.branch(map)))
            .map(Rc::new)
            .map_err(|e| first.locate(e))
    }

    pub(super) fn visit(
        &self,
        tf: &Transform2D,
        frame: &FrameContext<'_>,
        map: &CurveMap,
        mut visit: impl FnMut(usize, projected::Trace) -> Result<()>,
    ) -> Result<()> {
        let branch = self.branch(tf, frame, map)?;
        for (ordinal, piece) in self.pieces.iter().enumerate() {
            crate::operation::check()?;
            piece
                .traces(&branch, |trace| visit(ordinal, trace))
                .map_err(|e| e.with_prefix(&format!("source contour {}", self.contour)))?;
        }
        Ok(())
    }
}

impl Piece {
    fn traces(
        &self,
        branch: &Rc<CurveMap>,
        mut visit: impl FnMut(projected::Trace) -> Result<()>,
    ) -> Result<()> {
        self.visit(branch, |source, cell| {
            visit(projected::Trace::new(source, branch, self.command, cell))
        })
        .map_err(|e| self.locate(e))
    }

    fn unbounded(&self) -> bool {
        self.span.start.singular || self.span.end.singular
    }

    fn branch(&self, map: &CurveMap) -> CurveBranch {
        let p = self;
        let (x, y) = map.before.apply(
            match p.source {
                Source::Line(..) => p
                    .span
                    .start
                    .point(p.source)
                    .midpoint(p.span.end.point(p.source)),
                _ => p.source.point(p.span.start.t.midpoint(p.span.end.t)),
            }
            .into(),
        );
        let mut values = [x, y].map(BranchInput::BeforeInverse);
        // Adjacent representable cuts have no representable interior
        // parameter. An incident open-strip edge belongs to this branch
        // and identifies it exactly, even if evaluating the midpoint
        // rounds into the gap.
        for cut in [p.span.start, p.span.end] {
            if let Some((axis @ 0..=1, level)) = cut.edge.filter(|_| !cut.singular) {
                values[axis] = BranchInput::ScaleEdge(level);
            }
        }
        CurveBranch {
            values,
            negative: self.negative,
        }
    }
}

/// Partition a command once in source order, before any drawing window.
/// The sign arms select equations, never traversal order.
fn partition(arms: &[Boundaries<'_>], command: usize, source: Source) -> Result<Vec<Piece>> {
    let mut pieces = Vec::new();
    for bounds in arms {
        crate::operation::check()?;
        for span in retained(source, &bounds.axes, bounds.hidden(source)?)? {
            push(
                &mut pieces,
                Piece {
                    command,
                    occurrence: 0,
                    source,
                    span,
                    negative: bounds.negative,
                },
            )?;
        }
    }
    pieces.sort_unstable_by(|a, b| a.span.start.t.total_cmp(&b.span.start.t));
    Ok(pieces)
}

fn window(pieces: Vec<Piece>, panel: &viewport::Panel<'_>) -> Result<Vec<Piece>> {
    if panel.ink && pieces.iter().all(|p| !p.unbounded()) {
        return Ok(pieces);
    }
    let mut visible = Vec::new();
    for piece in pieces {
        if !panel.ink || piece.unbounded() {
            panel.clip(&piece, &mut visible)?;
        } else {
            push(&mut visible, piece)?;
        }
    }
    Ok(visible)
}

#[derive(Default)]
struct Runs {
    list: Vec<Run>,
    starts_visible: bool,
    connected: bool,
    cut: bool,
}

impl Runs {
    fn append(&mut self, piece: Piece) -> Result<()> {
        if !self.connected {
            if self.list.is_empty() {
                self.starts_visible = !self.cut;
            }
            push(&mut self.list, Run::default())?;
        }
        self.connected = true;
        push(&mut self.list.last_mut().expect("open run").pieces, piece)
    }

    fn connect(&mut self, pieces: impl IntoIterator<Item = Piece>) -> Result<()> {
        let mut reaches_end = false;
        for piece in pieces {
            let span = &piece.span;
            if span.start.t > 0. || span.start.singular {
                self.connected = false;
                self.cut = true;
            }
            reaches_end = span.end.t >= 1. && !span.end.singular;
            self.append(piece)?;
        }
        if !reaches_end {
            self.connected = false;
            self.cut = true;
        }
        Ok(())
    }

    fn finish(mut self, closed: bool) -> Result<Vec<Run>> {
        if closed && self.starts_visible && self.connected {
            if self.cut {
                // The first encounter determines the ordinal. Travel begins
                // at the last re-entry and continues through the old seam.
                let mut tail = self.list.pop().expect("connected tail");
                let head = &mut self.list[0];
                tail.pieces
                    .try_reserve(head.pieces.len())
                    .map_err(|_| Error::Render("pathtext seam allocation failed".into()))?;
                tail.pieces.append(&mut head.pieces);
                *head = tail;
            } else {
                self.list[0].closed = true;
            }
        }
        Ok(self.list)
    }
}

fn can_have_poles(map: &CurveMap) -> bool {
    map.scales.iter().any(open_domain) || (0..2).any(|i| map.reciprocal(i).is_some())
}

fn needs_partition(map: &CurveMap, frame: &FrameContext<'_>) -> bool {
    map.gaps(frame).iter().any(|g| !g.is_empty()) || can_have_poles(map)
}

/// Ordinary placement ordinals are independent of the ink window.
/// A pole can leave zero, one or many painted fragments. No such
/// fragment is a finite substitute for its parent label run.
#[derive(Default)]
pub(in super::super) struct Index {
    slots: Vec<Slot>,
    painted: usize,
    pub(in super::super) windows: Option<Windows>,
}

enum Slot {
    Pen(usize),
    Unbounded(crate::errors::Diagnostic),
    Empty,
}

impl Index {
    pub(super) fn new(visible: bool) -> Self {
        Self {
            windows: visible.then(Windows::default),
            ..Self::default()
        }
    }

    pub(in super::super) fn count(&self) -> usize {
        self.slots.len()
    }

    pub(in super::super) fn resolve(&self, part: usize) -> Result<usize> {
        match self.slots.get(part) {
            Some(Slot::Pen(i)) => Ok(*i),
            Some(Slot::Unbounded(d)) => Err(Error::Render(d.clone())),
            Some(Slot::Empty) => Err(super::direction_error()),
            None => Err(Error::Render(
                format!(
                    "missing pathtext part; {} continuous parts",
                    self.slots.len()
                )
                .into(),
            )),
        }
    }

    fn record(
        &mut self,
        full: Option<Full>,
        ink: &[Run],
        closed: bool,
        contour: usize,
        map: &CurveMap,
        raw: bool,
    ) -> Result<()> {
        if let Some(mut original) = full {
            // Both traversals have already joined retained seams. Only a
            // finite run looks up its first piece: it was never windowed,
            // and starts exactly one native pen-down.
            for (i, run) in ink.iter().enumerate() {
                crate::operation::check()?;
                original.origins[run.pieces[0].occurrence] = Some(self.painted + i);
            }
            for mut run in original.runs.finish(closed)? {
                run.contour = contour;
                let slot = match run.require_finite(map) {
                    Ok(()) => {
                        Slot::Pen(original.origins[run.pieces[0].occurrence].ok_or_else(|| {
                            Error::Render("missing native ink for finite pathtext part".into())
                        })?)
                    }
                    Err(Error::Render(d)) => Slot::Unbounded(d),
                    Err(e) => return Err(e),
                };
                push(&mut self.slots, slot)?;
            }
        } else if raw && ink.is_empty() {
            // Without domain or break selection, ordinary text indexes
            // contours, including MoveTo-only and zero-length contours.
            push(&mut self.slots, Slot::Empty)?;
        } else {
            for i in 0..ink.len() {
                crate::operation::check()?;
                push(&mut self.slots, Slot::Pen(self.painted + i))?;
            }
        }
        self.painted += ink.len();
        Ok(())
    }
}

/// Assemble the unwindowed topology from the very same ordered pieces
/// as ink. No second intersection search or branch projection.
#[derive(Default)]
struct Full {
    runs: Runs,
    origins: Vec<Option<usize>>,
}

impl Full {
    fn add(&mut self, pieces: &[Piece]) -> Result<()> {
        for _ in pieces {
            crate::operation::check()?;
            push(&mut self.origins, None)?;
        }
        self.runs.connect(pieces.iter().cloned())
    }
}

fn boundaries<'a>(map: &'a CurveMap, frame: &FrameContext<'a>) -> Result<Vec<Boundaries<'a>>> {
    let gaps = map.gaps(frame);
    let mut arms = Vec::new();
    for negative in [[false, false], [true, false], [false, true], [true, true]] {
        if (0..2).any(|i| match map.reciprocal(i) {
            None => negative[i],
            Some(c) => open_domain(&map.scales[i]) && negative[i] != c.is_sign_negative(),
        }) {
            continue;
        }
        push(
            &mut arms,
            Boundaries {
                axes: arm_axes(map, negative)?,
                negative,
                gaps,
                scales: &map.scales,
            },
        )?;
    }
    Ok(arms)
}

// Partition once in source order. Ink always visits the whole contour;
// keep the original pieces for panel clipping only on requested routes.
fn split(
    commands: &[crate::elements::PathCommand],
    range: Range<usize>,
    contour: usize,
    arms: &[Boundaries<'_>],
    panel: &viewport::Panel<'_>,
    visible: bool,
    index: Option<&mut Index>,
) -> Result<Vec<Run>> {
    let map = panel.map;
    let dual = index.is_some() && can_have_poles(map);
    let mut runs = Runs::default();
    let mut queued = index
        .as_ref()
        .and_then(|i| i.windows.as_ref())
        .map(|_| Vec::new());
    let mut ordinal = 0;
    let mut full = dual.then(Full::default);
    let closed = super::walk(&commands[range.clone()], range.start, |index, source| {
        if source.empty() {
            return Ok(());
        }
        let mut pieces = partition(arms, index, source)?;
        if full.is_some() || queued.is_some() {
            for piece in &mut pieces {
                piece.occurrence = ordinal;
                ordinal += 1;
            }
        }
        if let Some(full) = &mut full {
            full.add(&pieces)?;
        }
        let pieces = if let Some(queued) = &mut queued {
            let ink = window(pieces.clone(), panel)?;
            push(queued, pieces)?;
            ink
        } else if visible || panel.ink {
            window(pieces, panel)?
        } else {
            pieces
        };
        runs.connect(pieces)
    })
    .map_err(|e| e.with_prefix(&format!("source contour {contour}")))?;
    let mut runs = runs.finish(closed)?;
    if let Some(index) = index {
        if let Some(queued) = queued {
            index
                .windows
                .as_mut()
                .expect("panel index")
                .record(&runs, queued, ordinal, contour, closed)?;
        }
        index.record(
            full,
            &runs,
            closed,
            contour,
            map,
            !needs_partition(map, panel.frame),
        )?;
    }
    for run in &mut runs {
        run.contour = contour;
    }
    Ok(runs)
}

pub(super) fn visit_ink(
    path: &crate::elements::Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    map: &CurveMap,
    mut index: Option<&mut Index>,
    mut visit: impl FnMut(Run) -> Result<()>,
) -> Result<()> {
    let arms = boundaries(map, frame)?;
    let panel = viewport::Panel {
        tf,
        frame,
        map,
        ink: true,
    };
    let commands = path.commands();
    for (contour, range) in super::contours(commands).enumerate() {
        for run in split(
            commands,
            range?,
            contour,
            &arms,
            &panel,
            false,
            index.as_deref_mut(),
        )? {
            visit(run)?;
        }
    }
    Ok(())
}

/// Resume after the last requested run. A later joint trial can need
/// another part in the same contour, without revisiting the earlier cuts.
#[derive(Default)]
pub(super) struct Cursor {
    command: usize,
    contour: usize,
    ordinal: usize,
    pending: std::vec::IntoIter<Run>,
}

pub(super) enum Segment {
    Whole(usize, Range<usize>),
    Cut(Run),
}

impl Cursor {
    pub(super) fn next(
        &mut self,
        resolved: &super::super::ResolvedGuide<'_>,
        frame: &FrameContext<'_>,
        map: &CurveMap,
        first: usize,
    ) -> Result<Option<Segment>> {
        let guide = resolved.guide;
        let commands = resolved.geometry.path().commands();
        let cuts = guide.visible_only || needs_partition(map, frame);
        loop {
            if let Some(run) = self.pending.next() {
                self.ordinal += 1;
                if self.ordinal > first {
                    return Ok(Some(Segment::Cut(run)));
                }
                continue;
            }
            let Some(range) = super::contours(&commands[self.command..])
                .next()
                .transpose()?
            else {
                if self.ordinal > first {
                    return Ok(None);
                }
                let stage = if guide.visible_only {
                    " after visible_only panel clipping"
                } else if cuts {
                    " after domain and axis breaks"
                } else {
                    ""
                };
                return Err(Error::Render(
                    format!(
                        "missing pathtext part; {} continuous parts{stage}",
                        self.ordinal
                    )
                    .into(),
                ));
            };
            let range = self.command..self.command + range.end;
            self.command = range.end;
            let contour = self.contour;
            self.contour += 1;
            if cuts {
                let panel = viewport::Panel {
                    tf: &resolved.transform,
                    frame,
                    map,
                    ink: false,
                };
                self.pending = split(
                    commands,
                    range,
                    contour,
                    &boundaries(map, frame)?,
                    &panel,
                    guide.visible_only,
                    None,
                )?
                .into_iter();
            } else {
                self.ordinal += 1;
                if self.ordinal > first {
                    return Ok(Some(Segment::Whole(contour, range)));
                }
            }
        }
    }
}
