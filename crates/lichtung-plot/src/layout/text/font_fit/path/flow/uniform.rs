//! A common size is a fresh reflow on each actual member. Only the
//! certificate is shared; a common miss can change at any member's break.
use super::{search, Arc, Exhaustion, FitScope, Flow, Stability, TextPlanError, Trial};
use crate::layout::{
    fit::{FitKind, PlanError},
    text::font_fit::{uniform_group, Participant, UniformGroup},
};
use crate::Result;

impl Flow {
    pub(crate) fn uniform<G>(
        members: &mut [(Self, G)],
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
                flow.trial.as_ref()?;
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
            let mut probe = |trace: &Arc<Stability>, terminal| {
                joint(&group, members, trace, terminal, &mut more)
            };
            let at = |size| Arc::new(Stability::new(size, size));
            let mut selected = None;
            // Search starts at the ceiling and separately tries the floor.
            // A failed clamped proposal at the floor need not be tried twice.
            if group.target < group.maximum {
                selected = probe(&at(group.target), false)?;
            }
            if selected.is_none() && group.minimum < group.maximum {
                selected = search(
                    group.minimum,
                    group.maximum,
                    &[],
                    Exhaustion::Cells,
                    |trace| {
                        if trace.size.to_bits() == group.minimum.to_bits()
                            && group.target.to_bits() == group.minimum.to_bits()
                        {
                            return Ok(None);
                        }
                        probe(trace, false)
                    },
                )?;
            }
            // Apply each action once at the common floor, without regrouping.
            let selected = match selected {
                Some(trials) => trials,
                None => probe(&at(group.minimum), true)?.expect("terminal trial"),
            };
            for (i, trial) in group.indices.into_iter().zip(selected) {
                let (flow, owner) = &mut members[i];
                if trial.is_none() {
                    if !flow.hide {
                        let message = format!(
                            "uniform pathtext cannot finish its paragraph at common minimum {}",
                            group.minimum
                        );
                        let error = scope.failure(FitKind::Text, message).into_error();
                        return Err(context(owner, error));
                    }
                    flow.minimum = group.minimum;
                }
                flow.trial = trial;
            }
        }
        Ok(())
    }
}

fn joint<G>(
    group: &UniformGroup,
    members: &mut [(Flow, G)],
    trace: &Arc<Stability>,
    terminal: bool,
    more: &mut impl FnMut(&mut G) -> Result<Option<f64>>,
) -> Result<Option<Vec<Option<Trial>>>> {
    crate::operation::checkpoint()?;
    let mut trials = Vec::new();
    crate::data::source::reserve_source(&mut trials, group.indices.len())?;
    // Reject known misses before requesting any new part on another route.
    for &i in &group.indices {
        let flow = &members[i].0;
        let local = Trial::replay(&flow.basis, trace, &flow.capacities, flow.exhausted)?;
        if local.is_none() && !terminal {
            return Ok(None);
        }
        trials.push(local);
    }
    let mut selected = Vec::new();
    crate::data::source::reserve_source(&mut selected, trials.len())?;
    for (&i, local) in group.indices.iter().zip(trials) {
        let (flow, geometry) = &mut members[i];
        let trial = match local {
            Some((trial, true)) => Some(trial),
            Some((mut trial, false)) => loop {
                crate::operation::check()?;
                let Some(available) = more(geometry)? else {
                    flow.exhausted = true;
                    break None;
                };
                let capacity = flow.record(available)?;
                match trial.select(&flow.basis, capacity) {
                    Ok(true) => break Some(trial),
                    Ok(false) => (),
                    Err(TextPlanError::Fit(_)) => break None,
                    Err(error) => return Err(error.into()),
                }
            },
            None => None,
        };
        if trial.is_none() && !terminal {
            return Ok(None);
        }
        selected.push(trial);
    }
    Ok(Some(selected))
}
