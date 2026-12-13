//! Stage members needing joint sizing or ordered distinctness within one panel.
//! Ordinary routes keep Q itself; gaps keep a key into the panel's measured
//! route and parallel maps. Other members can release geometry immediately.

use super::{
    baseline::Window,
    path_fit::{uniform, Line},
    GroupKey, PlacedText, Result,
};
use crate::layout::fit::FitScope;
use crate::text::TextRequestContext;

pub(super) struct Placement {
    pub(super) group: Option<GroupKey>,
    pub(super) placed: Option<PlacedText>,
    pub(super) size: f64,
}

pub(super) struct Batch<G> {
    placements: Vec<Placement>,
    pending: Vec<uniform::Member<(usize, Window, G)>>,
}

impl<G> Batch<G> {
    pub(super) fn new() -> Self {
        Self {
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

    pub(super) fn placed(&mut self, slot: usize, placed: Option<PlacedText>) {
        self.placements[slot].placed = placed;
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
            self.placed(slot, Some(place(geometry, window, line)?));
        }
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        el: &crate::Element,
        request: &TextRequestContext<'_, '_>,
        scope: &FitScope,
        mut place: impl FnMut(G, Window, Line) -> Result<PlacedText>,
    ) -> Result<Vec<Placement>> {
        uniform::select(
            &mut self.pending,
            el.kind.declared_text().expect("pathtext"),
            request,
            scope,
        )?;
        for item in self.pending {
            let (slot, window, geometry) = item.owner;
            let (prior, rest) = self.placements.split_at_mut(slot);
            let output = &mut rest[0];
            output.size = item.size;
            if let Some(line) = item.line {
                let earlier = prior
                    .iter()
                    .filter_map(|p| p.placed.as_ref().map(|t| &t.plan));
                if !crate::layout::text::visibility::keep_distinct(&line.plan, earlier, scope)
                    .map_err(crate::layout::fit::PlanError::into_error)?
                {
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
