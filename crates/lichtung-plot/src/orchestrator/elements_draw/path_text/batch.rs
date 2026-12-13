//! Stage members needing joint sizing or ordered distinctness within one panel.
//! Ordinary routes keep Q itself; gaps keep a key into the panel's measured
//! route and parallel maps. Other members can release geometry immediately.

use super::{
    baseline::Window,
    path_fit::{uniform, Line},
    GroupKey, PlacedText, Result,
};
use crate::layout::{fit::FitScope, ResolvedTextPlan};
use crate::text::TextRequestContext;

pub(super) struct Placement {
    pub(super) group: Option<GroupKey>,
    pub(super) placed: Option<PlacedText>,
    pub(super) size: f64,
}

impl Placement {
    fn locate(&self, error: crate::Error) -> crate::Error {
        match &self.group {
            Some(key) => error.with_prefix(&format!("group {key:?}")),
            None => error,
        }
    }
}

fn keep(plan: &ResolvedTextPlan, prior: &[Placement], scope: &FitScope) -> Result<bool> {
    let earlier = prior
        .iter()
        .filter_map(|p| p.placed.as_ref().map(|t| &t.plan));
    crate::layout::text::visibility::keep_distinct(plan, earlier, scope)
        .map_err(crate::layout::fit::PlanError::into_error)
}

pub(super) struct Batch<'a, 'src, G> {
    request: &'a TextRequestContext<'a, 'src>,
    scope: &'a FitScope,
    placements: Vec<Placement>,
    pending: Vec<uniform::Member<(usize, Window, G)>>,
}

impl<'a, 'src, G> Batch<'a, 'src, G> {
    pub(super) fn new(request: &'a TextRequestContext<'a, 'src>, scope: &'a FitScope) -> Self {
        Self {
            request,
            scope,
            placements: Vec::new(),
            pending: Vec::new(),
        }
    }

    pub(super) fn slot(&mut self, group: Option<&GroupKey>, size: f64) -> Result<usize> {
        let index = self.placements.len();
        self.placements
            .try_reserve(1)
            .map_err(|_| crate::Error::Render("pathtext placement allocation failed".into()))?;
        self.placements.push(Placement {
            group: group.cloned(),
            placed: None,
            size,
        });
        Ok(index)
    }

    pub(super) fn place(&mut self, slot: usize, placed: PlacedText) {
        self.placements[slot].placed = Some(placed);
    }

    // Local sizing has populated only the assignment caches. Nothing is
    // frozen or reserved until every uniform role has a terminal outcome.
    pub(super) fn paragraphs<T, C>(
        &mut self,
        mut members: super::Paragraphs<T>,
        guide: &super::PathTextGuide,
        mut context: C,
        mut next: impl FnMut(&mut C, &mut T, usize) -> Result<Option<super::Assignment>>,
        mut place: impl FnMut(&mut C, super::Continuation<T>, ResolvedTextPlan) -> Result<PlacedText>,
    ) -> Result<()> {
        super::path_fit::Flow::uniform(
            &mut members,
            self.request,
            self.scope,
            |member| member.more(guide, |route, ordinal| next(&mut context, route, ordinal)),
            |member, e| self.placements[member.slot].locate(e),
        )?;
        for (flow, mut member) in members {
            let (prior, rest) = self.placements.split_at_mut(member.slot);
            let slot = &mut rest[0];
            slot.size = flow.size();
            let more = || member.more(guide, |route, ordinal| next(&mut context, route, ordinal));
            if let Some(plan) = flow.finish(more).map_err(|e| slot.locate(e))? {
                if keep(&plan, prior, self.scope)? {
                    slot.placed =
                        Some(place(&mut context, member, plan).map_err(|e| slot.locate(e))?);
                }
            }
        }
        Ok(())
    }

    pub(super) fn stage(
        &mut self,
        slot: usize,
        measured: super::Measured<'_>,
        geometry: G,
        place: impl FnOnce(G, Window, Line) -> Result<PlacedText>,
    ) -> Result<()> {
        let super::Measured {
            window,
            line,
            edited,
        } = measured;
        if line.plan.request.as_ref().is_some_and(|r| {
            r.get_fit()
                .is_some_and(|fit| fit.get_grouping() == crate::text::TextFitGrouping::Uniform)
                || r.get_overflow()
                    .and_then(crate::text::TextOverflow::get_ellipsis)
                    .is_some_and(|e| e.get_distinct() == Some(true))
        }) {
            self.pending
                .try_reserve(1)
                .map_err(|_| crate::Error::Render("uniform pathtext allocation failed".into()))?;
            self.pending.push(uniform::Member {
                size: line.plan.style.font_size,
                owner: (slot, window, geometry),
                edited: edited.map(crate::Text::try_copy).transpose()?,
                line: Some(line),
            });
        } else {
            self.place(slot, place(geometry, window, line)?);
        }
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        el: &crate::Element,
        mut place: impl FnMut(G, Window, Line) -> Result<PlacedText>,
    ) -> Result<Vec<Placement>> {
        uniform::select(
            &mut self.pending,
            el.kind.declared_text().expect("pathtext"),
            self.request,
            self.scope,
        )?;
        for item in self.pending {
            let (slot, window, geometry) = item.owner;
            let (prior, rest) = self.placements.split_at_mut(slot);
            let output = &mut rest[0];
            output.size = item.size;
            if let Some(line) = item.line {
                if !keep(&line.plan, prior, self.scope)? {
                    continue;
                }
                output.placed =
                    Some(place(geometry, window, line).map_err(|e| {
                        e.with_prefix(&format!("pathtext group {:?}", output.group))
                    })?);
            }
        }
        Ok(self.placements)
    }
}
