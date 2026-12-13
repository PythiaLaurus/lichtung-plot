//! Joint selection for one repeated path label in one panel. Only a
//! complete pen can be reused across different assignments.
use super::{evidence, policy, search, Evidence, Exhaustion, Line, Paragraph, Stability};
use crate::layout::{
    fit::{FitKind, FitScope, PlanError},
    text::font_fit::{uniform_group, Participant, UniformGroup},
};
use crate::text::{TextFailure, TextFitGrouping, TextFitPriority, TextLayout, TextRequestContext};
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
    exhausted: bool,
}

struct Joint<'a, 'src, T> {
    group: UniformGroup,
    members: &'a [Member<T>],
    original: &'a Text,
    request: &'a TextRequestContext<'a, 'src>,
    scope: &'a FitScope,
}

impl<T> Joint<'_, '_, T> {
    fn preferred(&self, i: usize) -> Option<f64> {
        let text = self.members[i].edited.as_ref().unwrap_or(self.original);
        let layout = text.get_layout()?;
        policy(layout)?;
        if layout.get_fit_priority() != Some(TextFitPriority::PreferredSizeFirst) {
            return None;
        }
        let role = &self.request.typography.axes.tick_label;
        Some(
            text.appearance(role)
                .theme
                .get_font_size()
                .clamp(self.group.minimum, self.group.maximum),
        )
    }

    fn trial(&self, size: f64, trace: Option<&Arc<Stability>>, marked: bool) -> Result<Trial> {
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
                let plan = &item.line.as_ref()?.plan;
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
            let local = item.line.as_ref().expect("eligible");
            let allow = marked
                || self
                    .preferred(i)
                    .is_some_and(|s| s.to_bits() == size.to_bits());
            // A locally clipped pen is a participant, not a successful trial.
            if trace.is_none()
                && local.fits()
                && item.size.to_bits() == size.to_bits()
                && (allow || local.plan.display_map.is_none())
            {
                continue;
            }
            let text = item.edited.as_ref().unwrap_or(self.original);
            let appearance = text.appearance(&self.request.typography.axes.tick_label);
            let authored = self.request.authored(text, appearance)?;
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
                let plan = paragraph.full(size, trace)?;
                if item.edited.is_none() {
                    shared = Some(plan.clone());
                }
                plan
            };
            let mut line = Line::new(plan, local.capacity)?;
            if !line.fits() {
                let mut no_views = true;
                if allow && appearance.layout.and_then(policy).is_some() {
                    let views = paragraph.views(&line, trace, floor)?;
                    no_views = views.exhausted;
                    if let Some(view) = views.selected {
                        line = view;
                    }
                }
                if !line.fits() {
                    miss = true;
                    if floor && no_views && !exhausted {
                        exhausted =
                            !matches!(evidence(&line.plan.lines[0], &bound)?, Evidence::General);
                    }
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

    fn pass(&self, marked: bool, proposals: &[f64]) -> Result<Trial> {
        let group = &self.group;
        let mut trial = self.trial(group.target, None, marked)?;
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
                let candidate = self.trial(trace.size, (!floor).then_some(trace), marked)?;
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

    fn choose(&self) -> Result<Trial> {
        let mut proposals = Vec::new();
        let mut marked = false;
        for &i in &self.group.indices {
            let local = self.members[i].line.as_ref().expect("eligible");
            if local.plan.request.as_ref().and_then(policy).is_some() {
                marked = true;
                if let Some(preferred) = self.preferred(i) {
                    if preferred > self.group.minimum
                        && preferred.to_bits() != self.group.target.to_bits()
                    {
                        proposals.try_reserve(1).map_err(|_| {
                            crate::Error::Render("pathtext size proposals allocation failed".into())
                        })?;
                        proposals.push(preferred);
                    }
                } else if local.plan.display_map.is_some() {
                    // ContentFirst already exhausted this member's entire
                    // complete interval, including the common subinterval.
                    return self.pass(true, &[]);
                }
            }
        }
        let complete = self.pass(false, &proposals)?;
        if complete.miss && marked {
            self.pass(true, &[])
        } else {
            Ok(complete)
        }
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
        }
        .choose()?;
        for (index, line) in trial.changed {
            let item = &mut members[index];
            item.size = line.plan.style.font_size;
            let failure = line
                .plan
                .request
                .as_ref()
                .and_then(TextLayout::get_overflow)
                .map(crate::text::TextOverflow::get_failure);
            item.line = if line.fits() || failure == Some(TextFailure::Clip) {
                Some(line)
            } else if failure == Some(TextFailure::Hide) {
                None
            } else {
                return Err(scope.failure(FitKind::Text, format!(
                    "uniform pathtext advance exceeds available length {} CSS px at common minimum {}",
                    super::pixels(line.capacity), minimum,
                )).into_error());
            };
        }
    }
    Ok(())
}
