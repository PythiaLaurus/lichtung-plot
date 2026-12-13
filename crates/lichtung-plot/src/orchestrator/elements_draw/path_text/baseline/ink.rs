//! Native Path ink shares the source partition with rigid labels, but
//! requires neither a regular tangent nor a measurable advance.

use super::{breaks, FrameContext, PathCommand, Transform2D};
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
        run.visit(tf, frame, map, |trace| {
            if start {
                let p = trace.point(0.)?;
                ink.push_projected(PathCommand::MoveTo(p.x, p.y))?;
                if let Some(tip) = start_tip.as_deref_mut().filter(|_| first) {
                    *tip = Some((p, -trace.velocity(0.)?.normalize()));
                }
                start = false;
            }
            trace.paint(|_, cmd| ink.push_projected(cmd))?;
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
