//! A common size is a fresh reflow on each actual member. Only the
//! certificate is shared; a common miss can change at any member's break.
use super::super::uniform::{allows_view, Attempt, Program};
use super::{
    policy, Arc, FitScope, Flow, Paragraph, Selected, Stability, TextAppearance,
    TextRequestContext, Trial,
};
use crate::layout::{
    fit::{FitKind, PlanError},
    text::font_fit::{uniform_group, Participant, UniformGroup},
};
use crate::Result;

impl Flow {
    fn appearance(&self) -> TextAppearance<'_> {
        TextAppearance {
            theme: self.role.as_ref().expect("uniform role"),
            layout: self.basis.request.as_ref(),
            exact_override: self.basis.style.exact_override,
        }
    }

    pub(crate) fn uniform<G>(
        members: &mut [(Self, G)],
        request: &TextRequestContext<'_, '_>,
        scope: &FitScope,
        mut more: impl FnMut(&mut G) -> Result<Option<f64>>,
        context: impl Fn(&G, crate::Error) -> crate::Error,
    ) -> Result<()> {
        if members.len() < 2 || members.iter().all(|(flow, _)| flow.role.is_none()) {
            return Ok(());
        }
        let mut visited = crate::data::source::collect_source(members.iter().map(|_| Ok(false)))?;
        for start in 0..members.len() {
            let Some(group) = uniform_group(start, &mut visited, scope, |i| {
                let flow = &members[i].0;
                flow.selected.as_ref()?;
                Some(Participant {
                    style: flow.role.as_ref()?,
                    contrast: None,
                    fit: flow.basis.request.as_ref()?.get_fit()?,
                    selected: flow.size(),
                })
            })
            .map_err(PlanError::into_error)?
            else {
                continue;
            };
            if group
                .indices
                .iter()
                .all(|&i| members[i].0.size().to_bits() == group.target.to_bits())
            {
                continue;
            }
            let joint = Joint {
                group: &group,
                request,
                scope,
                context: &context,
            };
            let at = |size| Arc::new(Stability::new(size, size));
            // A local Clip already exhausted the whole permitted interval,
            // hence also its intersection. It still constrains the floor.
            let trial = if group
                .indices
                .iter()
                .any(|&i| matches!(members[i].0.selected, Some(Selected::Clip)))
            {
                None
            } else {
                let program = Program::new(&group, |i| {
                    let flow = &members[i].0;
                    (
                        flow.appearance(),
                        matches!(flow.selected, Some(Selected::View(_))),
                    )
                })?;
                program.choose(|size, trace, marked| {
                    let trace = trace.cloned().unwrap_or_else(|| at(size));
                    joint
                        .trial(members, &trace, marked, false, &mut more)
                        .map(Attempt::reflow)
                })?
            };
            // Only now finish every survivor at the common floor. Do not
            // demand tails or markers for a known joint miss during search.
            let selected = match trial {
                Some(trials) => trials,
                None => joint
                    .trial(members, &at(group.minimum), true, true, &mut more)?
                    .expect("terminal trial"),
            };
            for (i, trial) in group.indices.into_iter().zip(selected) {
                let (flow, owner) = &mut members[i];
                flow.selected = trial;
                if flow.selected.is_none() {
                    flow.terminal(group.minimum, || {
                        let message = format!(
                            "uniform pathtext cannot finish its paragraph at common minimum {}",
                            group.minimum
                        );
                        context(owner, scope.failure(FitKind::Text, message).into_error())
                    })?;
                }
            }
        }
        Ok(())
    }
}

struct Joint<'a, 'src, G> {
    group: &'a UniformGroup,
    request: &'a TextRequestContext<'a, 'src>,
    scope: &'a FitScope,
    context: &'a dyn Fn(&G, crate::Error) -> crate::Error,
}

impl<G> Joint<'_, '_, G> {
    fn trial(
        &self,
        members: &mut [(Flow, G)],
        trace: &Arc<Stability>,
        marked: bool,
        terminal: bool,
        more: &mut impl FnMut(&mut G) -> Result<Option<f64>>,
    ) -> Result<Option<Vec<Option<Selected>>>> {
        crate::operation::checkpoint()?;
        let indices = &self.group.indices;
        let mut trials = Vec::new();
        crate::data::source::reserve_source(&mut trials, indices.len())?;
        // Reject known misses before requesting any new part on another route.
        for &i in indices {
            let (flow, owner) = &members[i];
            crate::operation::check()?;
            let allow = allows_view(self.group, flow.appearance(), trace.size, marked);
            let local = Trial::replay(&flow.basis, trace, &flow.parts)
                .map_err(|e| (self.context)(owner, e))?;
            if local.is_none() && !allow && !terminal {
                return Ok(None);
            }
            trials.push((local, allow));
        }
        let mut selected = Vec::new();
        crate::data::source::reserve_source(&mut selected, trials.len())?;
        for (&i, (local, allow)) in indices.iter().zip(trials) {
            let (flow, geometry) = &mut members[i];
            let trial = flow
                .parts
                .resume(&flow.basis, local, &mut || more(geometry))
                .map_err(|e| (self.context)(geometry, e))?;
            if trial.is_none() && !allow && !terminal {
                return Ok(None);
            }
            selected.push(trial.map(Selected::Complete));
        }
        // Admit markers only after all members which require complete
        // text have passed, unless resolving terminal actions at the floor.
        for (&i, selection) in indices.iter().zip(&mut selected) {
            if selection.is_some() {
                continue;
            }
            let (flow, geometry) = &mut members[i];
            if flow.basis.request.as_ref().and_then(policy).is_some() {
                // Bind the edited original tree, never the local display.
                let mut bound = *self.request;
                let analysis = flow.basis.1.as_ref().expect("original analysis");
                bound.trial.styles = analysis.paragraphs[0].context.styles.as_ref();
                let paragraph = Paragraph {
                    bound,
                    display: &flow.basis.source,
                    appearance: TextAppearance {
                        theme: flow.role.as_ref().expect("uniform role"),
                        layout: flow.basis.request.as_ref(),
                        exact_override: flow.basis.style.exact_override,
                    },
                    scope: self.scope,
                };
                *selection = flow
                    .parts
                    .views(&flow.basis, &paragraph, trace, &mut || more(geometry))
                    .map_err(|e| (self.context)(geometry, e))?;
            }
            if selection.is_none() && !terminal {
                return Ok(None);
            }
        }
        Ok(Some(selected))
    }
}
