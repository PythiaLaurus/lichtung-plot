//! Joint selection for one repeated path label in one panel. Retain the
//! measured assignment, never the projected carrier, in the size program.
use super::{evidence, search, shape, Evidence, Exhaustion, Line};
use crate::layout::{
    fit::{FitKind, FitScope, PlanError},
    text::font_fit::{stability::Stability, uniform_group, Participant, UniformGroup},
};
use crate::text::{TextFailure, TextRequestContext};
use crate::{Result, Text};
use std::sync::Arc;

pub(crate) struct Member<T> {
    pub(crate) owner: T,
    pub(crate) edited: Option<Text>,
    pub(crate) line: Option<Line>,
    pub(crate) size: f64,
}

struct Trial {
    changed: Vec<(usize, Line)>,
    miss: bool,
    // One nondecreasing pen already exceeds its assignment at the floor.
    exhausted: bool,
}

impl UniformGroup {
    fn trial<T>(
        &self,
        members: &[Member<T>],
        original: &Text,
        request: &TextRequestContext<'_, '_>,
        scope: &FitScope,
        size: f64,
        trace: Option<&Arc<Stability>>,
    ) -> Result<Trial> {
        let mut changed = Vec::new();
        crate::data::source::reserve_source(&mut changed, self.indices.len())?;
        let mut miss = false;
        let mut exhausted = false;
        // An unchanged label needs only one shaping per common size, even
        // when many routes have different capacities. Traced retries need
        // their own certificate for every reached rounding.
        let mut shared = if trace.is_none() {
            self.indices.iter().find_map(|&i| {
                let item = &members[i];
                (item.edited.is_none() && item.size.to_bits() == size.to_bits())
                    .then(|| item.line.as_ref().expect("eligible").plan.clone())
            })
        } else {
            None
        };
        for &i in &self.indices {
            crate::operation::check()?;
            let item = &members[i];
            if trace.is_none() && item.size.to_bits() == size.to_bits() {
                continue; // Already validated against this member's own Q.
            }
            let text = item.edited.as_ref().unwrap_or(original);
            let appearance = text.appearance(&request.typography.axes.tick_label);
            let plan = if let Some(plan) = shared.as_ref().filter(|_| item.edited.is_none()) {
                plan.clone()
            } else {
                let authored = request.authored(text, appearance)?;
                let (bound, display) = authored.bind(request);
                let plan = shape(&bound, display, appearance, scope, size, trace)?;
                if item.edited.is_none() {
                    shared = Some(plan.clone());
                }
                plan
            };
            let line = Line::new(plan, item.line.as_ref().expect("eligible").capacity)?;
            let pen = &line.plan.lines[0];
            if pen.logical_advance_quanta > line.capacity {
                miss = true;
                if size.to_bits() == self.minimum.to_bits() && !exhausted {
                    let authored = request.authored(text, appearance)?;
                    let (bound, _) = authored.bind(request);
                    exhausted = !matches!(evidence(pen, &bound)?, Evidence::General);
                }
            }
            changed.push((i, line));
        }
        Ok(Trial {
            changed,
            miss,
            exhausted,
        })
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
                fit: appearance.layout?.get_fit()?,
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
        let mut trial = group.trial(members, original, request, scope, group.target, None)?;
        if trial.miss && !trial.exhausted && group.minimum < group.maximum {
            // A construction can change across sizes. Probe complete pens
            // together with one stability certificate, before any Hide.
            let selected = search(
                group.minimum,
                group.maximum,
                &[],
                Exhaustion::Cells,
                |trace| {
                    let floor = trace.size.to_bits() == group.minimum.to_bits();
                    if floor && group.target.to_bits() == group.minimum.to_bits() {
                        return Ok(None); // The initial trial already holds this miss.
                    }
                    let candidate = group.trial(
                        members,
                        original,
                        request,
                        scope,
                        trace.size,
                        (!floor).then_some(trace),
                    )?;
                    if !candidate.miss || candidate.exhausted {
                        return Ok(Some(candidate));
                    }
                    if floor {
                        trial = candidate;
                    }
                    Ok(None)
                },
            )?;
            if let Some(selected) = selected {
                trial = selected;
            }
        }
        for (index, line) in trial.changed {
            let item = &mut members[index];
            item.size = line.plan.style.font_size;
            item.line = if line.plan.lines[0].logical_advance_quanta <= line.capacity {
                Some(line)
            } else if line
                .plan
                .request
                .as_ref()
                .and_then(crate::text::TextLayout::get_overflow)
                .is_some_and(|o| o.get_failure() == TextFailure::Hide)
            {
                None
            } else {
                return Err(scope.failure(FitKind::Text, format!(
                    "uniform pathtext advance exceeds available length {} CSS px at common minimum {}",
                    super::pixels(line.capacity), group.minimum,
                )).into_error());
            };
        }
    }
    Ok(())
}
