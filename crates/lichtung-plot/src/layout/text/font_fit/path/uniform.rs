//! Joint selection for one repeated path label in one panel. Only a
//! complete plan can be reused across different assignments.
use super::{policy, search, Exhaustion, Paragraph, Pens, Stability, TextAppearance};
use crate::layout::{
    fit::{FitScope, PlanError},
    text::font_fit::{uniform_group, Participant, UniformGroup},
};
use crate::text::{TextFailure, TextFitGrouping, TextFitPriority, TextLayout, TextRequestContext};
use crate::{Result, Text};
use std::sync::Arc;

pub(crate) struct Member<T> {
    pub(crate) owner: T,
    pub(crate) edited: Option<Text>,
    pub(crate) pens: Option<Pens>,
    pub(crate) size: f64,
}

pub(super) struct Attempt<T> {
    selected: T,
    miss: bool,
    exhausted: bool,
}

impl<T> Attempt<Option<T>> {
    // A failed reflow at the floor proves nothing about interior sizes.
    pub(super) fn reflow(selected: Option<T>) -> Self {
        Self {
            miss: selected.is_none(),
            selected,
            exhausted: false,
        }
    }
}

struct Joint<'a, 'src, T> {
    group: UniformGroup,
    members: &'a [Member<T>],
    original: &'a Text,
    request: &'a TextRequestContext<'a, 'src>,
    scope: &'a FitScope,
    context: &'a dyn Fn(&T, crate::Error) -> crate::Error,
}

impl<T> Joint<'_, '_, T> {
    fn trial(
        &self,
        size: f64,
        trace: Option<&Arc<Stability>>,
        marked: bool,
    ) -> Result<Attempt<Vec<(usize, Pens)>>> {
        let mut changed = Vec::new();
        crate::data::source::reserve_source(&mut changed, self.group.indices.len())?;
        let mut miss = false;
        let mut exhausted = false;
        let floor = size.to_bits() == self.group.minimum.to_bits();
        // A local abbreviation belongs only to its own Q. Even identical
        // declarations can require different retained graphemes.
        let mut shared = if trace.is_none() {
            self.group.indices.iter().find_map(|&i| {
                let item = &self.members[i];
                let plan = &item.pens.as_ref()?.plan;
                (item.edited.is_none()
                    && item.size.to_bits() == size.to_bits()
                    && plan.display_map.is_none())
                .then(|| plan.clone())
            })
        } else {
            None
        };
        for &i in &self.group.indices {
            crate::operation::check()?;
            let item = &self.members[i];
            let locate = |e| (self.context)(&item.owner, e);
            let local = item.pens.as_ref().expect("eligible");
            let text = item.edited.as_ref().unwrap_or(self.original);
            let appearance = text.appearance(&self.request.typography.axes.tick_label);
            let allow = allows_view(&self.group, appearance, size, marked);
            if trace.is_none()
                && item.size.to_bits() == size.to_bits()
                && (allow || local.plan.display_map.is_none())
            {
                if local.fits() {
                    continue;
                }
                // At the same floor a mapped Clip already has its full
                // original pens. Reuse them without counting a success.
                if local.limits.mapped() {
                    miss = true;
                    continue;
                }
            }
            let authored = self.request.authored(text, appearance).map_err(locate)?;
            let (bound, display) = authored.bind(self.request);
            let paragraph = Paragraph {
                bound,
                display,
                appearance,
                scope: self.scope,
            };
            let plan = if let Some(plan) = shared.as_ref().filter(|_| item.edited.is_none()) {
                plan.clone()
            } else {
                let plan = paragraph.full(size, trace).map_err(locate)?;
                if item.edited.is_none() {
                    shared = Some(plan.clone());
                }
                plan
            };
            let mut pens = Pens::new(plan, &local.limits).map_err(locate)?;
            if !pens.fits() {
                let mut no_views = true;
                if allow {
                    let views = paragraph.views(&pens, trace, floor).map_err(locate)?;
                    no_views = views.exhausted;
                    if let Some(view) = views.selected {
                        pens = view;
                    }
                }
                if !pens.fits() {
                    miss = true;
                    if floor && no_views && !exhausted {
                        exhausted = pens.exhausted(&bound).map_err(locate)?;
                    }
                }
            }
            changed.push((i, pens));
        }
        Ok(Attempt {
            selected: changed,
            miss,
            exhausted,
        })
    }

    fn choose(&self) -> Result<Vec<(usize, Pens)>> {
        // A locally clipped mapping already exhausted its entire interval,
        // including the common subinterval. Rebind every changed member at
        // the shared floor before any line is stationed or reserves a gap.
        if self.group.indices.iter().any(|&i| {
            let pens = self.members[i].pens.as_ref().expect("eligible");
            pens.limits.mapped() && !pens.fits()
        }) {
            return Ok(self.trial(self.group.minimum, None, false)?.selected);
        }
        let program = Program::new(&self.group, |i| {
            let item = &self.members[i];
            let text = item.edited.as_ref().unwrap_or(self.original);
            (
                text.appearance(&self.request.typography.axes.tick_label),
                item.pens
                    .as_ref()
                    .expect("eligible")
                    .plan
                    .display_map
                    .is_some(),
            )
        })?;
        program.choose(|size, trace, marked| self.trial(size, trace, marked))
    }
}

pub(super) fn allows_view(
    group: &UniformGroup,
    appearance: TextAppearance<'_>,
    size: f64,
    marked: bool,
) -> bool {
    appearance.layout.and_then(policy).is_some()
        && (marked || preferred(group, appearance).is_some_and(|s| s.to_bits() == size.to_bits()))
}

fn preferred(group: &UniformGroup, appearance: TextAppearance<'_>) -> Option<f64> {
    let layout = appearance.layout?;
    (layout.get_fit_priority() == Some(TextFitPriority::PreferredSizeFirst)).then(|| {
        appearance
            .theme
            .get_font_size()
            .clamp(group.minimum, group.maximum)
    })
}

/// One priority program for a single pen or a continued paragraph.
/// Only the predicate over the measured assignments differs.
pub(super) struct Program<'g> {
    group: &'g UniformGroup,
    proposals: Vec<f64>,
    marked: bool,
    require_marked: bool,
}

impl<'g> Program<'g> {
    pub(super) fn new<'a>(
        group: &'g UniformGroup,
        member: impl Fn(usize) -> (TextAppearance<'a>, bool),
    ) -> Result<Self> {
        let mut proposals = Vec::new();
        let mut marked = false;
        let mut require_marked = false;
        for &i in &group.indices {
            let (appearance, abbreviated) = member(i);
            if appearance.layout.and_then(policy).is_some() {
                marked = true;
                if let Some(size) = preferred(group, appearance) {
                    if size > group.minimum && size.to_bits() != group.target.to_bits() {
                        crate::data::source::reserve_source(&mut proposals, 1)?;
                        proposals.push(size);
                    }
                } else if abbreviated {
                    // ContentFirst already exhausted the entire common subinterval.
                    require_marked = true;
                    break;
                }
            }
        }
        Ok(Self {
            group,
            proposals,
            marked,
            require_marked,
        })
    }

    pub(super) fn choose<T>(
        &self,
        mut trial_at: impl FnMut(f64, Option<&Arc<Stability>>, bool) -> Result<Attempt<T>>,
    ) -> Result<T> {
        if !self.require_marked {
            let complete = self.pass(false, &self.proposals, &mut trial_at)?;
            if !complete.miss || !self.marked {
                return Ok(complete.selected);
            }
        }
        Ok(self.pass(true, &[], &mut trial_at)?.selected)
    }

    fn pass<T>(
        &self,
        marked: bool,
        proposals: &[f64],
        trial_at: &mut impl FnMut(f64, Option<&Arc<Stability>>, bool) -> Result<Attempt<T>>,
    ) -> Result<Attempt<T>> {
        let group = self.group;
        let mut trial = trial_at(group.target, None, marked)?;
        if !trial.miss
            || group.minimum.to_bits() == group.maximum.to_bits()
            || (trial.exhausted && proposals.is_empty())
        {
            return Ok(trial);
        }
        // One certificate spans all reached pens. Discrete preferred-size
        // exceptions must be visited even when the floor proves a full miss.
        let selected = search(
            group.minimum,
            group.maximum,
            proposals,
            Exhaustion::Cells,
            |trace| {
                let floor = trace.size.to_bits() == group.minimum.to_bits();
                if floor && group.target.to_bits() == group.minimum.to_bits() && !trial.exhausted {
                    return Ok(None);
                }
                let candidate = trial_at(trace.size, (!floor).then_some(trace), marked)?;
                if !candidate.miss || candidate.exhausted {
                    return Ok(Some(candidate));
                }
                if floor {
                    trial = candidate;
                }
                Ok(None)
            },
        )?;
        Ok(selected.unwrap_or(trial))
    }
}

/// Local spatial hides have already left the eligible set, just as for
/// authored text rows. A joint miss uses each member's action at the
/// common floor without recomputing the group after hiding a member.
pub(crate) fn select<T>(
    members: &mut [Member<T>],
    original: &Text,
    request: &TextRequestContext<'_, '_>,
    scope: &FitScope,
    context: impl Fn(&T, crate::Error) -> crate::Error,
) -> Result<()> {
    if members.len() < 2 {
        return Ok(());
    }
    let role = &request.typography.axes.tick_label;
    let mut visited = crate::data::source::collect_source(members.iter().map(|_| Ok(false)))?;
    for start in 0..members.len() {
        let Some(group) = uniform_group(start, &mut visited, scope, |i| {
            let item = &members[i];
            let appearance = item.edited.as_ref().unwrap_or(original).appearance(role);
            Some(Participant {
                style: appearance.theme,
                contrast: None,
                fit: appearance
                    .layout?
                    .get_fit()
                    .filter(|fit| fit.get_grouping() == TextFitGrouping::Uniform)?,
                selected: item.size,
            })
        })
        .map_err(PlanError::into_error)?
        else {
            continue;
        };
        if group
            .indices
            .iter()
            .all(|&i| members[i].size.to_bits() == group.target.to_bits())
        {
            continue;
        }
        let minimum = group.minimum;
        let trial = Joint {
            group,
            members,
            original,
            request,
            scope,
            context: &context,
        }
        .choose()?;
        for (index, pens) in trial {
            let item = &mut members[index];
            item.size = pens.plan.style.font_size;
            let failure = pens
                .plan
                .request
                .as_ref()
                .and_then(TextLayout::get_overflow)
                .map(crate::text::TextOverflow::get_failure);
            item.pens = if pens.fits() || (failure == Some(TextFailure::Clip) && !pens.over_cap()) {
                Some(pens)
            } else if failure == Some(TextFailure::Hide) {
                pens.limits.mapped().then_some(pens)
            } else {
                return Err(context(
                    &item.owner,
                    pens.miss(scope, minimum, true).into_error(),
                ));
            };
        }
    }
    Ok(())
}
