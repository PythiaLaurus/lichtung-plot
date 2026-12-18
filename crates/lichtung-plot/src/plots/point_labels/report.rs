//! Resolve the winning decisions in the same mounted context as picking.
use super::{
    solver::{Collision, Miss},
    PlacedLabels, PrimaryMarkTag,
};
use crate::{
    builder::PlotDescription,
    elements::{
        primary_emit::{public_slot, PrimaryRenderContext},
        ElementRef, Path2D,
    },
    layout::{PanelPath, Rect},
    Error, Result,
};

/// Why an observation label has no final paint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LabelHideReason {
    /// Suppressed by local edits or the text's visibility policy.
    Visibility,
    /// The initial collision count exceeded the explicit threshold.
    OverlapLimit,
    /// No complete fit within the assigned panel and search policy.
    UnresolvedConflict,
}

#[derive(Debug)]
pub(super) struct Decision {
    pub anchor: (f64, f64),
    pub bounds: Option<Rect>,
    pub displacement: Option<(f64, f64)>,
    pub leader: Option<[(f64, f64); 2]>,
    pub reason: Option<LabelHideReason>,
    pub conflicts: Vec<Collision>,
}

impl Decision {
    pub fn hidden(anchor: (f64, f64), miss: Miss) -> Self {
        Self {
            anchor,
            bounds: None,
            displacement: None,
            leader: None,
            reason: Some(miss.reason),
            conflicts: miss.conflicts,
        }
    }
}

/// A real conflict at suppression, in top-down CSS pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelConflict {
    reference: Option<ElementRef>,
    obstacle_rect: Rect,
    overlap: Rect,
}
impl LabelConflict {
    /// The opposing marker or label, when addressable.
    pub const fn reference(&self) -> Option<&ElementRef> {
        self.reference.as_ref()
    }
    /// Actual obstacle envelope before adding its clearance.
    pub const fn obstacle_rect(&self) -> Rect {
        self.obstacle_rect
    }
    /// Intersection of the two required clearance envelopes.
    pub const fn overlap(&self) -> Rect {
        self.overlap
    }
}

/// One label occurrence in top-down page CSS pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelRepelReport {
    reference: ElementRef,
    slot: usize,
    id: Option<usize>,
    anchor: [f64; 2],
    box_rect: Option<Rect>,
    offset: Option<[f64; 2]>,
    leader: Option<Path2D>,
    hide_reason: Option<LabelHideReason>,
    conflicts: Vec<LabelConflict>,
}
impl LabelRepelReport {
    /// Original member on its actual mounted declaration.
    pub const fn reference(&self) -> &ElementRef {
        &self.reference
    }
    /// Panel of this occurrence.
    pub const fn panel(&self) -> &PanelPath {
        self.reference.panel()
    }
    /// Original slot, before grouping or faceting.
    pub const fn row_slot(&self) -> usize {
        self.slot
    }
    /// Stable source identifier, if supplied.
    pub const fn row_id(&self) -> Option<usize> {
        self.id
    }
    /// Original projected point.
    pub const fn anchor(&self) -> [f64; 2] {
        self.anchor
    }
    /// Complete measured box including rotation and frame, before clearance.
    pub const fn box_rect(&self) -> Option<Rect> {
        self.box_rect
    }
    /// Solver movement from the authored label anchor, right and down.
    pub const fn offset(&self) -> Option<[f64; 2]> {
        self.offset
    }
    /// Actual shaft trimmed from marker ink to the label boundary.
    pub const fn leader(&self) -> Option<&Path2D> {
        self.leader.as_ref()
    }
    /// Whether the label was suppressed.
    pub const fn hidden(&self) -> bool {
        self.hide_reason.is_some()
    }
    /// Reason for suppression.
    pub const fn hide_reason(&self) -> Option<LabelHideReason> {
        self.hide_reason
    }
    /// Actual remaining collisions. Empty on success or a pure panel miss.
    pub fn conflicts(&self) -> &[LabelConflict] {
        &self.conflicts
    }

    pub(crate) fn place(&mut self, placed: crate::composition::ClippedView) -> Result<()> {
        let (sx, sy) = placed.view.scale();
        let (tx, ty) = placed.view.translation();
        self.anchor = [self.anchor[0] * sx + tx, self.anchor[1] * sy + ty];
        self.offset = self.offset.map(|[x, y]| [x * sx, y * sy]);
        self.box_rect = self.box_rect.map(|r| placed.view.page(r)).transpose()?;
        if let Some(path) = &mut self.leader {
            *path = path.map_affine(|(x, y)| (x * sx + tx, y * sy));
        }
        for c in &mut self.conflicts {
            crate::operation::check()?;
            c.obstacle_rect = placed.view.page(c.obstacle_rect)?;
            c.overlap = placed.view.page(c.overlap)?;
        }
        Ok(())
    }
}

fn rect(r: kurbo::Rect) -> Result<Rect> {
    Rect::new(r.x0, r.y0, r.width(), r.height())
}

impl PlacedLabels {
    pub(super) fn check_failure(&self, reference: Option<ElementRef>) -> Result<()> {
        let Some((_, record, failure)) = self.failure.as_deref() else {
            return Ok(());
        };
        let error = record.annotate(failure.clone().into_error());
        Err(match (error, reference) {
            (Error::Render(d), Some(r)) => {
                let context = d.context().clone().with_element(r);
                Error::Render(d.with_context(context))
            }
            (error, _) => error,
        })
    }

    pub(crate) fn report(
        &self,
        source: &PlotDescription,
        context: &PrimaryRenderContext,
    ) -> Result<()> {
        let reference =
            |tag: &PrimaryMarkTag| context.references(source, tag, &context.panel_path, None).2;
        if let Some((tag, ..)) = self.failure.as_deref() {
            self.check_failure(reference(tag))?;
        }
        let mut guard = context
            .drawn_collector
            .lock()
            .map_err(|_| Error::Render("drawn collector lock poisoned".into()))?;
        let out = &mut guard.label_repels;
        let start = out.len();
        crate::data::source::reserve_source(out, self.decisions.len())?;
        for (tag, d) in &self.decisions {
            crate::operation::check()?;
            let conflicts = crate::data::source::collect_source(d.conflicts.iter().map(|c| {
                let mut other = PrimaryMarkTag::role(c.obstacle.role);
                other.auxiliary_layer.clone_from(&tag.auxiliary_layer);
                let id = if other.auxiliary_layer.is_some() {
                    None
                } else {
                    source
                        .source_row_map()
                        .and_then(|rows| rows.get(c.obstacle.slot))
                };
                Ok(LabelConflict {
                    reference: reference(&other.with_row(c.obstacle.slot, id)),
                    obstacle_rect: rect(c.obstacle.bounds)?,
                    overlap: rect(c.overlap)?,
                })
            }))?;
            out.push(LabelRepelReport {
                reference: reference(tag)
                    .ok_or_else(|| Error::Render("missing observation label declaration".into()))?,
                slot: public_slot(source, tag).expect("bound label slot"),
                id: tag.row_id,
                anchor: d.anchor.into(),
                box_rect: d.bounds,
                offset: d.displacement.map(Into::into),
                leader: d
                    .leader
                    .map(|points| Path2D::from_points(points, false))
                    .transpose()?,
                hide_reason: d.reason,
                conflicts,
            });
        }
        crate::data::source::sort_source_by(&mut out[start..], |a, b| a.slot.cmp(&b.slot))?;
        Ok(())
    }
}
