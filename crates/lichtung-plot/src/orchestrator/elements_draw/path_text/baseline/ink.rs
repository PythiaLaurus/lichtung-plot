//! Native Path ink shares the source partition with rigid labels, but
//! requires neither a regular tangent nor a measurable advance.

pub(in super::super) use super::breaks::{Demand, Index, Windows};
mod cuts;
use super::{breaks, projected::Trace, FrameContext, Part, PathCommand, Transform2D};
use crate::elements::Path2D;
use crate::orchestrator::elements_draw::ArrowTips;
use crate::style::ArrowEnds;
use crate::{Error, Result};
use kurbo::BezPath;
use std::ops::{ControlFlow, Range};

fn push<T>(items: &mut Vec<T>, item: T) -> Result<()> {
    items
        .try_reserve(1)
        .map_err(|_| Error::Render("native path index allocation failed".into()))?;
    items.push(item);
    Ok(())
}

/// A real pen-down traversal. Run ordinals need not agree with source
/// contour numbers. Keep the exact traces and ink emitted by this visit.
pub(in super::super) struct Run {
    pub(in super::super) ink: Range<usize>,
    contour: usize,
    closed: bool,
    curved: bool,
    // Only a real command endpoint may carry a Data connector tip.
    connector: Option<(bool, bool)>,
    pieces: Vec<Piece>,
    cuts: Vec<(cuts::Site, cuts::Site)>,
}

struct Piece {
    parent: usize,
    reparameterized: bool,
    trace: Trace,
    commands: Range<usize>,
    // Interior parameters of the native chord approximation, if any.
    knots: Vec<f64>,
    // Filled lazily, only for a selected run.
    stations: Range<f64>,
}

impl Run {
    pub(in super::super) fn measure(&mut self) -> Result<Part> {
        self.measure_traces()
            .map_err(|e| e.with_prefix(&format!("source contour {}", self.contour)))
    }

    fn measure_traces(&mut self) -> Result<Part> {
        let mut part = Part {
            source_contour: self.contour,
            closed: self.closed,
            ..Part::default()
        };
        for piece in &mut self.pieces {
            crate::operation::check()?;
            let start = part.length;
            piece
                .trace
                .source
                .check_angle()
                .map_err(|e| piece.trace.locate(e))?;
            piece
                .trace
                .measure(&mut part)
                .map_err(|e| piece.trace.locate(e))?;
            piece.stations = start..part.length;
        }
        part.finish()
    }

    pub(in super::super) fn connector_tips(
        &self,
        ends: ArrowEnds,
        tips: &mut ArrowTips,
    ) -> Result<bool> {
        let Some((first, last)) = self.connector else {
            return Ok(false);
        };
        if first && ends != ArrowEnds::End {
            if let Some(piece) = self.pieces.first() {
                tips.start = Some(tip(&piece.trace, true)?);
            }
        }
        if last && ends != ArrowEnds::Start {
            if let Some(piece) = self.pieces.last() {
                tips.end = Some(tip(&piece.trace, false)?);
            }
        }
        Ok(true)
    }

    pub(in super::super) fn needs_dash_plan(&self) -> bool {
        self.closed || self.curved
    }

    /// Keep complete paint commands, including the original tessellation.
    /// Only the two boundary pieces can require new endpoints.
    pub(super) fn append(
        &self,
        part: &Part,
        ink: &[PathCommand],
        path: &mut BezPath,
        a: f64,
        b: f64,
    ) -> Result<()> {
        if path.is_empty() {
            if a == 0. {
                let PathCommand::MoveTo(x, y) = ink[self.ink.start] else {
                    unreachable!("native run starts at MoveTo")
                };
                path.move_to((x, y));
            } else {
                path.move_to(part.sample(a, false, false)?.0);
            }
        }
        let first = self.pieces.partition_point(|p| p.stations.end <= a);
        for piece in self.pieces[first..]
            .iter()
            .take_while(|p| p.stations.start < b)
        {
            crate::operation::check()?;
            let lo = a.max(piece.stations.start);
            let hi = b.min(piece.stations.end);
            let commands = &ink[piece.commands.clone()];
            if lo <= piece.stations.start && hi >= piece.stations.end {
                piece.replay(commands, path)?;
            } else if matches!(commands[0], PathCommand::LineTo(..)) {
                // Flattening and measurement subdivide independently. Keep
                // interior vertices by source parameter, never by proximity
                // or by measuring the polyline in place of the baseline.
                if piece.knots.is_empty() {
                    // Axial lines can be linear in CSS distance but highly
                    // nonlinear in source t. Use the actual baseline point.
                    path.line_to(part.sample(hi, false, false)?.0);
                    continue;
                }
                let start = if lo <= piece.stations.start {
                    0.
                } else {
                    part.trace_parameter(lo)?
                };
                let end = if hi >= piece.stations.end {
                    1.
                } else {
                    part.trace_parameter(hi)?
                };
                if start >= end {
                    return Err(Error::Render(
                        "pathtext gap loses native paint parameter precision".into(),
                    ));
                }
                piece.append(commands, path, start, end, piece.trace.point(end)?)?;
            } else {
                part.visit_interval(lo, hi, |curve, t0, t1| {
                    curve.append_offset(t0, t1, 0., path)
                })?;
            }
        }
        Ok(())
    }
}

impl Part {
    pub(super) fn trace_parameter(&self, station: f64) -> Result<f64> {
        let edge = &self.edges[self.edge_at(station)];
        let t = edge.parameter(station, 0.)?;
        let domain = edge.curve.domain();
        Ok(domain.start + t * (domain.end - domain.start))
    }
}

pub(in crate::orchestrator::elements_draw) fn project(
    path: &Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    map: &super::CurveMap,
    connector: Option<(ArrowEnds, &mut ArrowTips)>,
) -> Result<Path2D> {
    project_with(path, tf, frame, map, connector, None)
}

pub(in super::super) fn indexed(
    path: &Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    map: &super::CurveMap,
    demand: Option<&mut Demand<'_>>,
) -> Result<(Path2D, Vec<Run>, Index)> {
    let mut index = Index::default();
    let mut runs = Vec::new();
    let ink = project_with(
        path,
        tf,
        frame,
        map,
        None,
        Some((
            breaks::Capture {
                index: &mut index,
                demand,
            },
            &mut runs,
        )),
    )?;
    Ok((ink, runs, index))
}

fn tip(trace: &Trace, start: bool) -> Result<(kurbo::Point, kurbo::Vec2)> {
    let t = if start { 0. } else { 1. };
    let v = trace.velocity(t)?.normalize();
    Ok((trace.point(t)?, if start { -v } else { v }))
}

fn project_with(
    path: &Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    map: &super::CurveMap,
    connector: Option<(ArrowEnds, &mut ArrowTips)>,
    capture: Option<(breaks::Capture<'_, '_>, &mut Vec<Run>)>,
) -> Result<Path2D> {
    let (mut start_tip, mut end_tip) = match connector {
        Some((ends, tips)) => (
            (ends != ArrowEnds::End).then_some(&mut tips.start),
            (ends != ArrowEnds::Start).then_some(&mut tips.end),
        ),
        None => (None, None),
    };
    let mut ink = Path2D::new().fill_rule(path.get_fill_rule());
    let (parts, mut index) = capture.unzip();
    breaks::visit_runs::<()>(path, tf, frame, map, breaks::Clip::Ink(parts), |run| {
        let (first, last) = run.connector_ends(path.commands().len());
        let begin = ink.commands().len();
        let mut pieces = Vec::new();
        let mut curved = false;
        let mut terminal = None;
        let mut start = true;
        run.visit(tf, frame, map, |parent, trace| {
            if start {
                let p = trace.point(0.)?;
                ink.push_projected(PathCommand::MoveTo(p.x, p.y))?;
                if let Some(dest) = start_tip.as_deref_mut().filter(|_| first) {
                    *dest = Some(tip(&trace, true)?);
                }
                start = false;
            }
            let first_cmd = ink.commands().len();
            let mut knots = Vec::new();
            let is_curve = trace.paint(|t, cmd| {
                if index.is_some() && t < 1. {
                    push(&mut knots, t)?;
                }
                ink.push_projected(cmd)
            })?;
            if index.is_some() {
                curved |= is_curve;
                push(
                    &mut pieces,
                    Piece {
                        parent,
                        reparameterized: run.reparameterized(parent, &trace),
                        trace,
                        commands: first_cmd..ink.commands().len(),
                        knots,
                        stations: 0. ..0.,
                    },
                )?;
            } else if last && end_tip.is_some() {
                terminal = Some(trace);
            }
            Ok(())
        })?;
        if let (Some(dest), Some(trace)) = (end_tip.as_deref_mut(), terminal) {
            *dest = Some(tip(&trace, false)?);
        }
        if run.closed && !start {
            ink.push_projected(PathCommand::Close)?;
        }
        if let Some(items) = index.as_deref_mut() {
            push(
                items,
                Run {
                    ink: begin..ink.commands().len(),
                    contour: run.contour,
                    closed: run.closed,
                    curved,
                    connector: Some((first, last)),
                    pieces,
                    cuts: Vec::new(),
                },
            )?;
        }
        Ok(ControlFlow::Continue(()))
    })?;
    Ok(ink)
}

// The ordinary affine projector expands each arc in place. Its command
// ranges distinguish the connector from the sweep without a second map.
pub(in super::super) fn affine_indexed(
    path: &Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    map: &super::CurveMap,
    demand: Option<&mut Demand<'_>>,
) -> Result<(Path2D, Vec<Run>, Index)> {
    let mut ranges = Vec::new();
    let ink = super::super::super::project_affine(path, tf, frame, map, |range| {
        push(&mut ranges, range)
    })?;
    let contours = super::contours(ink.commands()).collect::<Result<Vec<_>>>()?;
    let mut index = Index::default();
    let mut pens = Vec::new();
    breaks::visit_runs::<()>(
        path,
        tf,
        frame,
        map,
        breaks::Clip::Ink(Some(breaks::Capture {
            index: &mut index,
            demand,
        })),
        |run| {
            let mut pieces = Vec::new();
            let mut curved = false;
            run.visit(tf, frame, map, |parent, trace| {
                let mut commands = ranges[trace.command].clone();
                if matches!(path.commands()[trace.command], PathCommand::Arc(_)) {
                    if matches!(trace.source, super::Source::Arc(_)) {
                        commands.start += 1;
                    } else {
                        commands.end = commands.start + 1;
                    }
                }
                curved |= !matches!(trace.source, super::Source::Line(..));
                push(
                    &mut pieces,
                    Piece {
                        trace,
                        parent,
                        reparameterized: false,
                        commands,
                        knots: Vec::new(),
                        stations: 0. ..0.,
                    },
                )
            })?;
            push(
                &mut pens,
                Run {
                    ink: contours[run.contour].clone(),
                    contour: run.contour,
                    closed: run.closed,
                    curved,
                    connector: None,
                    pieces,
                    cuts: Vec::new(),
                },
            )?;
            Ok(ControlFlow::Continue(()))
        },
    )?;
    Ok((ink, pens, index))
}
