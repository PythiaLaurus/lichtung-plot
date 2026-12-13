//! Stage members needing joint sizing or ordered distinctness within one panel.
//! Ordinary routes keep Q itself; gaps keep a key into the panel's measured
//! route and parallel maps. Other members can release geometry immediately.

use super::{
    path_fit::{uniform, Pens},
    Continuation, GroupKey, PlacedText, Result,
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

fn keep(
    plan: &ResolvedTextPlan,
    prior: &[Placement],
    scope: &FitScope,
    mandatory: bool,
) -> Result<bool> {
    let earlier = prior
        .iter()
        .filter_map(|p| p.placed.as_ref().map(|t| &t.plan));
    crate::layout::text::visibility::keep_distinct(plan, earlier, scope, mandatory)
        .map_err(crate::layout::fit::PlanError::into_error)
}

pub(super) struct Batch<'a, 'src, G> {
    request: &'a TextRequestContext<'a, 'src>,
    scope: &'a FitScope,
    placements: Vec<Placement>,
    pending: Vec<uniform::Member<Continuation<G>>>,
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

    // Local sizing has populated only the assignment caches. Nothing is
    // frozen or reserved until every uniform role has a terminal outcome.
    pub(super) fn paragraphs<T, C>(
        &mut self,
        mut members: super::Paragraphs<T>,
        guide: &super::PathTextGuide,
        mut context: C,
        mut next: impl FnMut(&mut C, &mut T, usize) -> Result<Option<super::Assignment>>,
        mut place: impl FnMut(
            &mut C,
            super::Continuation<T>,
            ResolvedTextPlan,
        ) -> Result<Option<PlacedText>>,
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
                if keep(&plan, prior, self.scope, false)? {
                    slot.placed = place(&mut context, member, plan).map_err(|e| slot.locate(e))?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn stage(
        &mut self,
        member: Continuation<G>,
        measured: super::Measured<'_>,
        place: impl FnOnce(Continuation<G>, Pens) -> Result<Option<PlacedText>>,
    ) -> Result<()> {
        let super::Measured { pens, edited } = measured;
        if !pens.hidden()
            && pens.plan.request.as_ref().is_some_and(|r| {
                r.get_fit()
                    .is_some_and(|fit| fit.get_grouping() == crate::text::TextFitGrouping::Uniform)
                    || r.get_overflow()
                        .and_then(crate::text::TextOverflow::get_ellipsis)
                        .is_some_and(|e| e.get_distinct() == Some(true))
            })
        {
            self.pending
                .try_reserve(1)
                .map_err(|_| crate::Error::Render("uniform pathtext allocation failed".into()))?;
            self.pending.push(uniform::Member {
                size: pens.plan.style.font_size,
                owner: member,
                edited: edited.map(crate::Text::try_copy).transpose()?,
                pens: Some(pens),
            });
        } else {
            let slot = member.slot;
            self.placements[slot].placed = place(member, pens)?;
        }
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        el: &crate::Element,
        mut place: impl FnMut(Continuation<G>, Pens) -> Result<Option<PlacedText>>,
    ) -> Result<Vec<Placement>> {
        uniform::select(
            &mut self.pending,
            el.kind.declared_text().expect("pathtext"),
            self.request,
            self.scope,
            |member, e| self.placements[member.slot].locate(e),
        )?;
        for item in self.pending {
            let (prior, rest) = self.placements.split_at_mut(item.owner.slot);
            let output = &mut rest[0];
            output.size = item.size;
            if let Some(mut pens) = item.pens {
                if !pens.hidden()
                    && !keep(&pens.plan, prior, self.scope, pens.mapped())
                        .map_err(|e| output.locate(e))?
                {
                    if !pens.mapped() {
                        continue;
                    }
                    // A duplicate still needs every mandatory frame, even
                    // for blanks. Validate without retaining ink or gaps.
                    pens.duplicate = true;
                }
                output.placed = place(item.owner, pens).map_err(|e| output.locate(e))?;
            }
        }
        Ok(self.placements)
    }
}
