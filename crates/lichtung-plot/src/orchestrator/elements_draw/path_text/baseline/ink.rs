//! Native Path ink shares the source partition with rigid labels, but
//! requires neither a regular tangent nor a measurable advance.

use super::{breaks, projected::Trace, FrameContext, PathCommand, Source, Transform2D};
use crate::elements::Path2D;
use crate::orchestrator::elements_draw::ArrowTips;
use crate::style::ArrowEnds;
use crate::Result;
use std::ops::ControlFlow;

pub(in crate::orchestrator::elements_draw) fn project(
    path: &Path2D,
    tf: &Transform2D,
    frame: &FrameContext<'_>,
    map: &super::CurveMap,
    connector: Option<(ArrowEnds, &mut ArrowTips)>,
) -> Result<Path2D> {
    let (mut start_tip, mut end_tip) = match connector {
        Some((ends, tips)) => (
            (ends != ArrowEnds::End).then_some(&mut tips.start),
            (ends != ArrowEnds::Start).then_some(&mut tips.end),
        ),
        None => (None, None),
    };
    let mut ink = Path2D::new().fill_rule(path.get_fill_rule());
    breaks::visit_runs::<()>(path, tf, frame, map, breaks::Clip::Ink, |run| {
        let (first, last) = run.connector_ends(path.commands().len());
        let mut terminal = None;
        let mut start = true;
        run.visit(tf, frame, map, |branch, command, source, cell| {
            let trace = Trace::new(source, branch, command, cell);
            if start {
                let p = trace.point(0.)?;
                ink.push_projected(PathCommand::MoveTo(p.x, p.y))?;
                if let Some(tip) = start_tip.as_deref_mut().filter(|_| first) {
                    *tip = Some((p, -trace.velocity(0.)?.normalize()));
                }
                start = false;
            }
            // Restrict before mapping controls, on this retained side only.
            match source {
                Source::Quad(q) if branch.affine() => {
                    let (a, b) = branch.point(q.p1.into())?;
                    let (x, y) = branch.point(q.p2.into())?;
                    ink.push_projected(PathCommand::QuadTo(a, b, x, y))
                }
                Source::Cubic(c) if branch.affine() => {
                    let (a, b) = branch.point(c.p1.into())?;
                    let (u, v) = branch.point(c.p2.into())?;
                    let (x, y) = branch.point(c.p3.into())?;
                    ink.push_projected(PathCommand::CubicTo(a, b, u, v, x, y))
                }
                _ => trace.flatten(|p| ink.push_projected(PathCommand::LineTo(p.x, p.y))),
            }?;
            if last && end_tip.is_some() {
                terminal = Some(trace);
            }
            Ok(())
        })?;
        if let (Some(tip), Some(trace)) = (end_tip.as_deref_mut(), terminal) {
            *tip = Some((trace.point(1.)?, trace.velocity(1.)?.normalize()));
        }
        if run.closed && !start {
            ink.push_projected(PathCommand::Close)?;
        }
        Ok(ControlFlow::Continue(()))
    })?;
    Ok(ink)
}
