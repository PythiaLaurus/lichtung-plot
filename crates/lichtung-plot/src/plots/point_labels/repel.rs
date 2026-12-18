//! Use the selected text plan and final marker paint. No text is reshaped
//! and no projection, scale, or data coordinate changes during the search.

use super::{
    markers::Markers,
    report::{Decision, LabelHideReason},
    solver::{Miss, Solver},
    PlacedLabels, PrimaryMarkTag,
};
use crate::{
    coordinates::space::FrameContext,
    elements::{picking_scene::vector_contours, point_labels::LabelRecord},
    layout::{
        fit::{FitKind, FitScope},
        text::placement::footprint,
        PixelRect,
    },
    orchestrator::elements_draw::{self, DrawOp},
    render::{
        backend::{self, PlacedText, Point2D},
        geometry::GeometryBox,
        primitives::CanonicalPlannedText,
    },
    style::StyleOverride,
    text::{LabelRepel, RepelFailure},
    theme::ResolvedTheme,
    Result,
};
use kurbo::{ParamCurve, ParamCurveNearest, Point, Rect, Shape};

fn page(b: PixelRect, h: f64) -> Rect {
    Rect::new(b.x0, h - b.y1, b.x1, h - b.y0)
}

pub(super) fn anchor(point: Point2D, h: f64) -> Result<(f64, f64)> {
    let p = crate::render::coordinates::canonical_points_iter(&[point], "label anchor")
        .next()
        .expect("one point")?
        .inverted(h)?
        .value();
    Ok((p.x, p.y))
}

pub(super) fn hidden(at: (f64, f64)) -> Decision {
    Decision::hidden(
        at,
        Miss {
            reason: LabelHideReason::Visibility,
            conflicts: Vec::new(),
        },
    )
}

#[derive(Debug)]
pub(super) struct Leader {
    pub ops: Vec<DrawOp>,
    pub ink: GeometryBox,
    endpoints: [(f64, f64); 2],
}

fn nearest(label: &PlacedText, h: f64, from: Point, bounds: Rect) -> Result<Point> {
    let mut result = Point::new(
        from.x.clamp(bounds.x0, bounds.x1),
        from.y.clamp(bounds.y0, bounds.y1),
    );
    let mut distance = f64::INFINITY;
    let mut visit = |path: kurbo::BezPath| {
        for segment in path.segments() {
            crate::operation::check()?;
            let candidate = segment.nearest(from, 1. / 1024.);
            if candidate.distance_sq < distance {
                distance = candidate.distance_sq;
                result = segment.eval(candidate.t);
            }
        }
        Ok(())
    };
    if label.plan.frame.is_some() {
        let painted = CanonicalPlannedText::new(label.placement, &label.plan, h, None)?;
        if let Some(frame) = &painted.0.frame {
            vector_contours(&frame.vector, visit)?;
        }
    } else if label.placement.rotation != 0. {
        let mut local = label.placement;
        local.rotation = 0.;
        let r = page(
            crate::layout::text::placement::logical_bounds(local, &label.plan)?,
            h,
        );
        let center = (local.position.x, h - local.position.y);
        visit(
            kurbo::Affine::rotate_about(label.placement.rotation.to_radians(), center)
                * r.to_path(0.),
        )?;
    }
    Ok(result)
}

pub(super) struct Repeller<'a, 'f> {
    policy: &'a LabelRepel,
    theme: &'a ResolvedTheme,
    frame: &'a FrameContext<'f>,
    solver: Solver<'a>,
    markers: Markers,
}

impl<'a, 'f> Repeller<'a, 'f> {
    pub fn new(
        policy: &'a LabelRepel,
        theme: &'a ResolvedTheme,
        frame: &'a FrameContext<'f>,
        panel: PixelRect,
        mut markers: Markers,
    ) -> Result<Self> {
        let p = page(
            backend::validate_clip_region(panel)?.panel(),
            frame.figure_height,
        );
        let solver = Solver::new(policy, p, markers.bounds(p)?)?;
        Ok(Self {
            policy,
            theme,
            frame,
            solver,
            markers,
        })
    }

    fn leader(
        &self,
        label: &PlacedText,
        bounds: Rect,
        slot: usize,
        at: Point,
    ) -> Result<Option<Leader>> {
        let stroke = match self.policy.get_leader() {
            StyleOverride::Disabled => return Ok(None),
            StyleOverride::Set(stroke) => stroke,
            StyleOverride::Inherited => self.theme.annotations.get_label_leader(),
        };
        let h = self.frame.figure_height;
        let end = nearest(label, h, at, bounds)?;
        if at == end {
            return Ok(None);
        }
        let start = self.markers.contact(slot, at, end)?;
        if start == end || start.distance(end) < self.policy.get_min_leader_px() {
            return Ok(None);
        }
        let endpoints = [start.into(), end.into()];
        let ops = elements_draw::label_leader(
            endpoints,
            stroke,
            self.policy.get_leader_arrow(),
            self.frame,
            self.theme,
        )?;
        let Some(b) = crate::elements::drawn::compute_clipped_ink_bounds(&ops, &[], h, None)?
        else {
            return Ok(None);
        };
        let ink = GeometryBox {
            left: b.left(),
            right: b.left() + b.width(),
            bottom: h - b.top() - b.height(),
            top: h - b.top(),
            weight: 1.,
        };
        Ok(Some(Leader {
            ops,
            ink,
            endpoints,
        }))
    }

    pub fn place(
        &mut self,
        placed: &mut PlacedText,
        tag: &PrimaryMarkTag,
        point: Point2D,
        scope: &FitScope,
        selected: &mut PlacedLabels,
        record: LabelRecord,
    ) -> Result<Option<Leader>> {
        let slot = tag.row_slot.expect("bound label slot");
        let h = self.frame.figure_height;
        let at = anchor(point, h)?;
        if placed.plan.lines.is_empty() {
            selected.decisions.push((tag.clone(), hidden(at)));
            return Ok(None);
        }
        // Visibility can attach the panel clip at the original anchor.
        // It belongs to the panel, not the moving label: translating it
        // would let a clipped sliver pass for a complete fit. Keep local
        // text bounds; the accepted placement is inside the panel.
        placed.plan.clear_paint_region();
        let canonical = backend::validate_planned_text(placed.placement, &placed.plan)?;
        placed.placement.position = canonical.position.value();
        placed.placement.rotation = canonical.rotation.value();
        let before = page(footprint(placed.placement, &placed.plan)?, h);
        let d = match self.solver.place(before, slot)? {
            Ok(d) => d,
            Err(miss) => {
                if self.policy.get_failure() == RepelFailure::Error
                    && miss.reason != LabelHideReason::OverlapLimit
                    && selected.failure.is_none()
                {
                    let failure = scope
                        .child(crate::layout::AddressRole::Annotation, slot)?
                        .failure(
                            FitKind::OverlayCollision,
                            format!(
                                "repel: {:?}, {} remaining conflicts in assigned panel",
                                miss.reason,
                                miss.conflicts.len()
                            ),
                        );
                    selected.failure = Some(Box::new((tag.clone(), record, failure)));
                }
                selected
                    .decisions
                    .push((tag.clone(), Decision::hidden(at, miss)));
                placed.plan = placed.plan.clone().hide()?;
                return Ok(None);
            }
        };
        *placed = placed.shifted(d.x, -d.y);
        let final_box = footprint(placed.placement, &placed.plan)?;
        let bounds = page(final_box, h);
        self.solver.accept(slot, bounds)?;
        let leader = self.leader(placed, bounds, slot, at.into())?;
        selected.decisions.push((
            tag.clone(),
            Decision {
                anchor: at,
                bounds: Some(crate::layout::Rect::from_panel(final_box, h)?),
                displacement: Some((d.x, d.y)),
                leader: leader.as_ref().map(|l| l.endpoints),
                reason: None,
                conflicts: Vec::new(),
            },
        ));
        Ok(leader)
    }
}
