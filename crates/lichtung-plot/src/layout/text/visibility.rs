//! Text-only group reduction; all source positions and original indices survive.

use crate::layout::{
    fit::{FitKind, FitScope, PlanError},
    PixelRect,
};
use crate::text::layout::VisibilityProgram;
use crate::text::{TextFailure, TextVisibility};

pub(crate) struct Candidate {
    pub(crate) index: usize,
    pub(crate) position: f64,
    pub(crate) bounds: PixelRect,
}

/// Freeze visibility once per actual owner group, retaining hidden source plans.
pub(crate) fn apply(
    plans: &mut [crate::render::backend::PlacedText],
    indices: &[usize],
    region: PixelRect,
    vertical: bool,
    scope: &FitScope,
) -> Result<(), PlanError> {
    let mut visited = crate::data::source::collect_source(plans.iter().map(|_| Ok(false)))?;
    for start in 0..plans.len() {
        if visited[start] {
            continue;
        }
        let Some(policy) = plans[start]
            .plan
            .request
            .as_ref()
            .and_then(|request| request.instructions().visibility.clone())
        else {
            continue;
        };
        let members = crate::data::source::collect_source(
            (start..plans.len())
                .filter(|&index| plans[index].plan.request == plans[start].plan.request)
                .map(Ok),
        )?;
        let eligible =
            crate::data::source::collect_source(members.iter().map(|&index| Ok(indices[index])))?;
        let candidates = crate::data::source::collect_source(members.iter().map(|&index| {
            let text = &plans[index];
            Ok(Candidate {
                index: indices[index],
                position: if vertical {
                    text.placement.position.y
                } else {
                    text.placement.position.x
                },
                bounds: super::placement::footprint(text.placement, &text.plan)?,
            })
        }))?;
        let failure = plans[start]
            .plan
            .request
            .as_ref()
            .and_then(|request| request.instructions().overflow.as_ref())
            .map_or(TextFailure::Error, |overflow| overflow.failure);
        let selected = reduce(&policy, &eligible, &candidates, region, failure, scope)?;
        for (&index, visible) in members.iter().zip(selected) {
            visited[index] = true;
            if !visible {
                plans[index].plan = plans[index].plan.clone().hide()?;
            } else if failure == TextFailure::Clip {
                plans[index].plan = plans[index].plan.clone().clip_region(region);
            }
        }
    }
    require_distinct(plans, scope)
}

pub(crate) fn require_distinct(
    plans: &mut [crate::render::backend::PlacedText],
    scope: &FitScope,
) -> Result<(), PlanError> {
    for index in 0..plans.len() {
        let (earlier, rest) = plans.split_at_mut(index);
        let plan = &mut rest[0].plan;
        if !keep_distinct(plan, earlier.iter().map(|p| &p.plan), scope, false)? {
            *plan = plan.clone().hide()?;
        }
    }
    Ok(())
}

/// Compare in actual owner order, after fitting and before any stroke gaps.
/// Only the later occurrence's explicit policy can suppress it.
pub(crate) fn keep_distinct<'a>(
    plan: &super::ResolvedTextPlan,
    mut earlier: impl Iterator<Item = &'a super::ResolvedTextPlan>,
    scope: &FitScope,
    mandatory: bool,
) -> Result<bool, PlanError> {
    fn display(source: &str) -> impl Iterator<Item = char> + '_ {
        source
            .chars()
            .filter(|&ch| !super::ellipsis::bidi_control(ch))
    }
    // Compare actual mandatory lines, not the encoding of their separators.
    // Soft continuation still compares the unbroken display.
    let same = |prior: &super::ResolvedTextPlan| {
        if mandatory {
            prior.lines.len() == plan.lines.len()
                && prior.lines.iter().zip(&plan.lines).all(|(a, b)| {
                    display(&prior.source[a.source_span.range()])
                        .eq(display(&plan.source[b.source_span.range()]))
                })
        } else {
            display(&prior.source).eq(display(&plan.source))
        }
    };
    let Some(overflow) = plan
        .request
        .as_ref()
        .and_then(|r| r.instructions().overflow.as_ref())
    else {
        return Ok(true);
    };
    if plan.lines.is_empty()
        || overflow
            .ellipsis
            .as_ref()
            .is_none_or(|e| e.distinct != Some(true))
        || !earlier.any(|prior| !prior.lines.is_empty() && same(prior))
    {
        return Ok(true);
    }
    match overflow.failure {
        TextFailure::Error => Err(scope
            .failure(FitKind::Text, "text views become ambiguous after ellipsis")
            .into()),
        TextFailure::Hide => Ok(false),
        TextFailure::Clip | TextFailure::Visible => Ok(true),
    }
}

/// Required groups use the same transformed footprint as reduction and painting.
pub(crate) fn require_nonoverlap(
    plans: &mut [crate::render::backend::PlacedText],
    scope: &FitScope,
) -> Result<(), PlanError> {
    let mut occupied: Vec<(usize, PixelRect)> = Vec::new();
    crate::data::source::reserve_source(&mut occupied, plans.len())?;
    for index in 0..plans.len() {
        let allows = |plan: &super::ResolvedTextPlan| {
            plan.request.as_ref().is_some_and(|request| {
                request.instructions().overlap == Some(crate::text::TextOverlap::Allow)
            })
        };
        if allows(&plans[index].plan) {
            continue;
        }
        let bounds = super::placement::footprint(plans[index].placement, &plans[index].plan)?;
        for &(prior, previous) in &occupied {
            if !intersects(bounds, previous, 0.0) {
                continue;
            }
            let failure = |plan: &super::ResolvedTextPlan| {
                plan.request
                    .as_ref()
                    .and_then(|request| request.instructions().overflow.as_ref())
                    .map_or(TextFailure::Error, |overflow| overflow.failure)
            };
            match (failure(&plans[index].plan), failure(&plans[prior].plan)) {
                (TextFailure::Hide, _) => {
                    plans[index].plan = plans[index].plan.clone().hide()?;
                    break;
                }
                (_, TextFailure::Hide) => plans[prior].plan = plans[prior].plan.clone().hide()?,
                (TextFailure::Visible | TextFailure::Clip, _)
                | (_, TextFailure::Visible | TextFailure::Clip) => {}
                _ => {
                    return Err(scope
                        .failure(FitKind::OverlayCollision, "required text labels overlap")
                        .into())
                }
            }
        }
        occupied.push((index, bounds));
    }
    Ok(())
}

fn intersects(a: PixelRect, b: PixelRect, gap: f64) -> bool {
    a.width() > 0.0
        && a.height() > 0.0
        && b.width() > 0.0
        && b.height() > 0.0
        && a.x0 < b.x1 + gap
        && b.x0 < a.x1 + gap
        && a.y0 < b.y1 + gap
        && b.y0 < a.y1 + gap
}

#[expect(
    clippy::too_many_lines,
    reason = "one deterministic group transaction applies boundary filtering, protected endpoints, the chosen reduction and its terminal action"
)]
pub(crate) fn reduce(
    policy: &TextVisibility,
    eligible: &[usize],
    candidates: &[Candidate],
    region: PixelRect,
    failure: TextFailure,
    scope: &FitScope,
) -> Result<Vec<bool>, PlanError> {
    let mut visible = crate::data::source::collect_source(candidates.iter().map(|candidate| {
        let in_bounds = policy.boundary.is_none_or(|tolerance| {
            let margin = tolerance.get();
            candidate.bounds.x0 >= region.x0 - margin
                && candidate.bounds.x1 <= region.x1 + margin
                && candidate.bounds.y0 >= region.y0 - margin
                && candidate.bounds.y1 <= region.y1 + margin
        });
        Ok(in_bounds && policy.includes(candidate.index, eligible))
    }))?;
    let mut order = crate::data::source::collect_source(
        (0..candidates.len())
            .filter(|&index| visible[index])
            .map(Ok),
    )?;
    crate::data::source::sort_source_by(&mut order, |a, b| {
        candidates[*a]
            .position
            .total_cmp(&candidates[*b].position)
            .then_with(|| candidates[*a].index.cmp(&candidates[*b].index))
    })?;
    let protected = |index: usize| policy.protects(candidates[index].index, eligible);
    let overlaps = |a: usize, b: usize| {
        intersects(
            candidates[a].bounds,
            candidates[b].bounds,
            policy.separation.get(),
        )
    };
    match policy.program {
        VisibilityProgram::All | VisibilityProgram::Every { .. } => return Ok(visible),
        VisibilityProgram::Greedy => {
            let mut kept = crate::data::source::collect_source(
                order
                    .iter()
                    .copied()
                    .filter(|&index| protected(index))
                    .map(Ok),
            )?;
            for &index in &order {
                if protected(index) {
                    continue;
                }
                if kept.iter().all(|&prior| !overlaps(index, prior)) {
                    crate::data::source::reserve_source(&mut kept, 1)?;
                    kept.push(index);
                } else {
                    visible[index] = false;
                }
            }
        }
        VisibilityProgram::Parity => {
            while order
                .iter()
                .enumerate()
                .any(|(index, &a)| order[index + 1..].iter().any(|&b| overlaps(a, b)))
            {
                let mut ordinal = 0;
                let before = order.len();
                order.retain(|&index| {
                    if protected(index) {
                        return true;
                    }
                    ordinal += 1;
                    let keep = ordinal % 2 == 0;
                    visible[index] = keep;
                    keep
                });
                if order.len() == before {
                    break;
                }
            }
        }
    }
    let conflicts = order
        .iter()
        .copied()
        .filter(|&index| visible[index])
        .enumerate()
        .any(|(ordinal, a)| {
            order
                .iter()
                .copied()
                .filter(|&index| visible[index])
                .skip(ordinal + 1)
                .any(|b| overlaps(a, b))
        });
    if conflicts {
        match failure {
            TextFailure::Error => {
                return Err(scope
                    .failure(
                        FitKind::Text,
                        "protected text labels cannot satisfy group separation",
                    )
                    .into())
            }
            TextFailure::Hide => visible.fill(false),
            TextFailure::Clip | TextFailure::Visible => {}
        }
    }
    Ok(visible)
}
