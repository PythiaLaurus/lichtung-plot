//! Fit visual pens to measured path travel. Ink, leading and local
//! displacements never consume travel. Each view has its own measured pen.

mod flow;
pub(crate) mod uniform;
pub(crate) use flow::Flow;

use super::{
    line_limit, metric_ceiling, pixels, search, stability::Stability, Affine, ExactRational,
    Exhaustion, PhysicalTextAlignment,
};
use crate::layout::{
    fit::{FitKind, FitOutcome, FitScope, PlanError},
    text::{ellipsis, path::PathUnits, request::bound_capacity, scale_design, TextLinePlan},
    ResolvedTextPlan,
};
use crate::text::{
    TextAppearance, TextDirection, TextElision, TextEllipsis, TextFit, TextFitPriority, TextLayout,
    TextRequestContext,
};
use crate::Result;
use std::sync::Arc;

// A cache key is the whole ordered assignment, including the unrounded
// travel used by size proposals. None denotes the ordinary single pen.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Limit {
    part: Option<usize>,
    available: u64,
    capacity: i64,
}

impl Limit {
    fn context(self, index: usize, error: crate::Error) -> crate::Error {
        match self.part {
            Some(part) => error.with_prefix(&format!("line {}, part {part}", index + 1)),
            None => error,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Limits(Arc<[Limit]>);

impl Limits {
    pub(crate) fn new(windows: impl Iterator<Item = (Option<usize>, f64)>) -> Result<Self> {
        let limits = crate::data::source::collect_source(windows.map(|(part, available)| {
            Ok(Limit {
                part,
                available: available.to_bits(),
                capacity: bound_capacity(available, i64::MAX)?,
            })
        }))?;
        Ok(Self(limits.into()))
    }

    fn mapped(&self) -> bool {
        self.0[0].part.is_some()
    }
}

pub(crate) struct Pens {
    pub(crate) plan: ResolvedTextPlan,
    pub(crate) units: Vec<PathUnits>,
    limits: Limits,
}

impl Pens {
    fn new(plan: ResolvedTextPlan, limits: &Limits) -> Result<Self> {
        let mapped = limits.mapped();
        let lines = plan.lines.len();
        if lines != limits.0.len() {
            return Err(if mapped {
                crate::Error::Data(
                    format!(
                        "pathtext line_parts: {} assignments for {lines} mandatory lines",
                        limits.0.len()
                    )
                    .into(),
                )
            } else {
                crate::Error::Render("pathtext requires a single line".into())
            });
        }
        // Validate every visual pen before classifying a spatial miss.
        let units =
            crate::data::source::collect_source(plan.lines.iter().enumerate().map(|(i, line)| {
                PathUnits::for_line(line, plan.style.font_size, mapped)
                    .map_err(|e| limits.0[i].context(i, e))
            }))?;
        Ok(Self {
            plan,
            units,
            limits: limits.clone(),
        })
    }

    fn over_cap(&self) -> bool {
        self.plan
            .request
            .as_ref()
            .and_then(line_limit)
            .is_some_and(|n| n < self.plan.lines.len())
    }

    fn misses(&self) -> impl Iterator<Item = (usize, &TextLinePlan, Limit)> {
        self.plan
            .lines
            .iter()
            .zip(self.limits.0.iter().copied())
            .enumerate()
            .filter_map(|(i, (line, limit))| {
                (line.logical_advance_quanta > limit.capacity).then_some((i, line, limit))
            })
    }

    fn fits(&self) -> bool {
        !self.over_cap() && self.misses().next().is_none()
    }

    pub(crate) fn hidden(&self) -> bool {
        !self.fits()
            && self
                .plan
                .request
                .as_ref()
                .and_then(TextLayout::get_overflow)
                .is_some_and(|o| o.get_failure() == crate::text::TextFailure::Hide)
    }

    fn exhausted(&self, request: &TextRequestContext<'_, '_>) -> Result<bool> {
        for (_, line, _) in self.misses() {
            if !matches!(evidence(line, request)?, Evidence::General) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn miss(
        &self,
        scope: &FitScope,
        minimum: f64,
        uniform: bool,
    ) -> crate::layout::fit::FitFailure {
        if self.over_cap() {
            return scope.failure(FitKind::Text, "pathtext exceeds the line cap");
        }
        let (i, line, limit) = self.misses().next().expect("overlong pen");
        let context = limit
            .part
            .map_or_else(String::new, |p| format!("line {}, part {p}: ", i + 1));
        let kind = if uniform { "uniform " } else { "" };
        let floor = if uniform { "common minimum" } else { "minimum" };
        let views = if self.plan.request.as_ref().and_then(policy).is_some() {
            "; no nonempty ellipsis view fits"
        } else {
            ""
        };
        scope.failure(FitKind::Text, format!(
            "{context}{kind}pathtext advance {} does not fit available length {} CSS px at permitted sizes ({floor} {minimum}){views}",
            pixels(line.logical_advance_quanta), f64::from_bits(limit.available)
        ))
    }
}

fn policy(layout: &TextLayout) -> Option<&TextEllipsis> {
    layout.get_overflow()?.get_ellipsis()
}

struct Paragraph<'a, 'src> {
    bound: TextRequestContext<'a, 'src>,
    display: &'a str,
    appearance: TextAppearance<'a>,
    scope: &'a FitScope,
}

struct Views {
    selected: Option<Pens>,
    exhausted: bool,
}

impl Paragraph<'_, '_> {
    fn shape(
        &self,
        request: &TextRequestContext<'_, '_>,
        display: &str,
        direction: TextDirection,
        size: f64,
        trace: Option<&Arc<Stability>>,
    ) -> Result<ResolvedTextPlan> {
        crate::operation::checkpoint()?;
        let style = self.appearance.theme.clone().font_size(size)?;
        let mut trial = *request;
        trial.trial.size_trace = trace;
        let plan = trial
            .plan_text_quanta_scoped(
                display,
                &style,
                i64::MAX,
                PhysicalTextAlignment::Start,
                "pathtext",
                self.appearance.exact_override,
                direction,
                self.scope,
            )
            .map_err(PlanError::into_error)?;
        Ok(plan.with_request(self.appearance.layout))
    }

    fn full(&self, size: f64, trace: Option<&Arc<Stability>>) -> Result<ResolvedTextPlan> {
        let direction = self
            .appearance
            .layout
            .and_then(TextLayout::get_direction)
            .unwrap_or_default();
        self.shape(&self.bound, self.display, direction, size, trace)
            .map(|plan| plan.without_analysis())
    }

    // Single pens and continued paragraphs use exactly the same views.
    // A failed literal view must not enter the ordinary query cache.
    fn abbreviate<T>(
        &self,
        basis: &ResolvedTextPlan,
        trace: &Arc<Stability>,
        mut measure: impl FnMut(
            ResolvedTextPlan,
            &TextRequestContext<'_, '_>,
        ) -> Result<Option<(ResolvedTextPlan, T)>>,
    ) -> Result<Option<(ResolvedTextPlan, T)>> {
        let layout = self.appearance.layout.expect("marked request");
        ellipsis::abbreviate(
            &self.bound,
            self.display,
            layout,
            basis,
            policy(layout).expect("ellipsis"),
            |candidate, view, direction| {
                // An empty marker can retain real text but cannot create
                // an empty path placement or reserve a padded gap.
                if view.chars().all(ellipsis::bidi_control) {
                    return Ok(None);
                }
                let plan = self.shape(candidate, view, direction, trace.size, Some(trace))?;
                measure(plan, candidate)
            },
        )
    }

    /// The original pen has already failed. Keep the original admission,
    /// base direction, inline styles and synthetic fragment map together.
    fn views(&self, basis: &Pens, trace: Option<&Arc<Stability>>, floor: bool) -> Result<Views> {
        let layout = self.appearance.layout.expect("marked request");
        let policy = policy(layout).expect("ellipsis");
        let size = basis.plan.style.font_size;
        let local;
        let trace = if let Some(trace) = trace {
            trace
        } else {
            local = Arc::new(Stability::new(size, size));
            &local
        };
        // Middle can retain a different pair of endpoints at another size.
        let mut exhausted = floor && policy.position != TextElision::Middle;
        let selected = self.abbreviate(&basis.plan, trace, |plan, candidate| {
            let plan = plan.without_analysis();
            let pens = Pens::new(plan.clone(), &basis.limits)?;
            if pens.fits() {
                return Ok(Some((plan, pens.units)));
            }
            if exhausted && !pens.exhausted(candidate)? {
                exhausted = false;
            }
            Ok(None)
        })?;
        Ok(Views {
            selected: selected.map(|(plan, units)| Pens {
                plan,
                units,
                limits: basis.limits.clone(),
            }),
            exhausted,
        })
    }

    fn complete(&self, natural: &Pens, minimum: f64, maximum: f64) -> Result<Option<Pens>> {
        let target = natural.plan.style.font_size;
        let mut proposal = target;
        let mut upper = maximum;
        let mut general = false;
        let mut nonlinear = false;
        for (line, limit) in natural.plan.lines.iter().zip(natural.limits.0.iter()) {
            crate::operation::check()?;
            // A ratio proposes a size, never a proof for fixed or constructed boxes.
            let missed = line.logical_advance_quanta > limit.capacity;
            if missed {
                let ratio = f64::from_bits(limit.available) / pixels(line.logical_advance_quanta);
                proposal = proposal.min((target * ratio).max(minimum));
            }
            match evidence(line, &self.bound)? {
                Evidence::Affine(advance) => {
                    if missed {
                        upper = upper.min(target);
                    } else if upper <= target {
                        continue;
                    }
                    let Some(ceiling) = metric_ceiling(minimum, upper, |size| {
                        let value = advance.at(&ExactRational::design(1, size, 1024)?)?;
                        Ok(value.nearest_even_i64("pathtext advance")? <= limit.capacity)
                    })?
                    else {
                        return Ok(None);
                    };
                    upper = ceiling;
                }
                Evidence::Nondecreasing => nonlinear |= missed,
                Evidence::General => general = true,
            }
        }
        let exhaustion = if general {
            Exhaustion::Cells
        } else {
            upper = upper.min(if nonlinear { proposal } else { target });
            Exhaustion::Floor
        };
        Ok(search(minimum, upper, &[proposal], exhaustion, |trace| {
            let candidate = Pens::new(self.full(trace.size, Some(trace))?, &natural.limits)?;
            if candidate.fits() {
                return Ok(Some(Some(candidate)));
            }
            // One monotone failure at the floor excludes the entire member,
            // even beside a construction with nonmonotone advance.
            Ok(
                (trace.size.to_bits() == minimum.to_bits() && candidate.exhausted(&self.bound)?)
                    .then_some(None),
            )
        })?
        .flatten())
    }

    fn fit(&self, natural: &Pens, minimum: f64, maximum: f64) -> Result<Option<Pens>> {
        let target = natural.plan.style.font_size;
        let layout = self.appearance.layout.unwrap_or(&TextLayout::EMPTY);
        let marked = policy(layout);
        let preferred_first = marked.is_some()
            && layout.get_fit_priority() == Some(TextFitPriority::PreferredSizeFirst);
        if preferred_first {
            if let Some(line) = self.views(natural, None, false)?.selected {
                return Ok(Some(line));
            }
        }
        if minimum < maximum {
            if let Some(line) = self.complete(natural, minimum, maximum)? {
                return Ok(Some(line));
            }
        }
        let Some(policy) = marked else {
            return Ok(None);
        };
        if minimum.to_bits() == maximum.to_bits() {
            return if preferred_first {
                Ok(None)
            } else {
                Ok(self.views(natural, None, false)?.selected)
            };
        }
        // No complete size fits. Test real views, never a scaled marker
        // or an estimate based on the width of the omitted source.
        Ok(
            search(minimum, maximum, &[target], Exhaustion::Cells, |trace| {
                let floor = trace.size.to_bits() == minimum.to_bits();
                let measured;
                let basis = if trace.size.to_bits() == target.to_bits()
                    && policy.position != TextElision::Middle
                {
                    natural
                } else {
                    measured = Pens::new(self.full(trace.size, Some(trace))?, &natural.limits)?;
                    &measured
                };
                let views = self.views(basis, Some(trace), floor)?;
                Ok((views.exhausted || views.selected.is_some()).then_some(views.selected))
            })?
            .flatten(),
        )
    }
}

/// One unchanged declaration in one panel. Only equal assignments may
/// reuse a selected view. The preferred plan always holds the full source.
#[derive(Default)]
pub(crate) struct Shared {
    preferred: Option<ResolvedTextPlan>,
    fitted: std::collections::HashMap<Limits, FitOutcome<ResolvedTextPlan>>,
}

pub(crate) fn measure(
    request: &TextRequestContext<'_, '_>,
    text: &crate::Text,
    appearance: TextAppearance<'_>,
    limits: Limits,
    scope: &FitScope,
    shared: Option<&mut Shared>,
) -> Result<FitOutcome<Pens>> {
    use crate::text::TextFailure;
    let preferred = appearance.theme.get_font_size();
    let layout = appearance.layout.unwrap_or(&TextLayout::EMPTY);
    let failure = layout
        .get_overflow()
        .map_or(TextFailure::Error, crate::text::TextOverflow::get_failure);
    if limits.mapped() && (policy(layout).is_some() || failure == TextFailure::Visible) {
        return Err(crate::Error::Data(
            "pathtext line_parts requires complete text with Error, Hide or Clip overflow".into(),
        ));
    }
    let fit = layout.get_fit().unwrap_or_else(TextFit::fixed);
    let (minimum, maximum) = fit.bounds(preferred)?;
    let target = preferred.clamp(minimum, maximum);
    let cache = shared.is_some()
        && (limits.mapped()
            || fit.get_grouping() == crate::text::TextFitGrouping::Uniform
            || policy(layout).is_some());
    let mut local = Shared::default();
    let shared = shared.unwrap_or(&mut local);
    if let Some(previous) = shared.fitted.get(&limits) {
        return Ok(match previous {
            FitOutcome::Measured(plan) => FitOutcome::Measured(Pens::new(plan.clone(), &limits)?),
            FitOutcome::Miss(miss) => FitOutcome::Miss(miss.clone()),
        });
    }
    let cached = if let Some(plan) = &shared.preferred {
        let pens = Pens::new(plan.clone(), &limits)?;
        if pens.fits() {
            return Ok(FitOutcome::Measured(pens));
        }
        Some(pens)
    } else {
        None
    };
    let authored = request.authored(text, appearance)?;
    let (bound, display) = authored.bind(request);
    let paragraph = Paragraph {
        bound,
        display,
        appearance,
        scope,
    };
    let natural = if let Some(pens) = cached {
        pens
    } else {
        let plan = paragraph.full(target, None)?;
        shared.preferred = Some(plan.clone());
        Pens::new(plan, &limits)?
    };
    if natural.fits() {
        return Ok(FitOutcome::Measured(natural));
    }
    let selected = if natural.over_cap() {
        // A travel mask cannot remove a mandatory line or merge it into
        // another pen. Reject this before staging any Uniform participant.
        if failure == TextFailure::Clip {
            return Ok(FitOutcome::Miss(natural.miss(scope, minimum, false)));
        }
        None
    } else {
        paragraph.fit(&natural, minimum, maximum)?
    };
    let outcome = if let Some(pens) = selected {
        FitOutcome::Measured(pens)
    } else if limits.mapped() || failure == TextFailure::Clip {
        // Keep the actual failing line for diagnostics. For mapped Hide,
        // validate the floor pens on their carriers before discarding them.
        let floor = if target.to_bits() == minimum.to_bits() {
            natural
        } else {
            Pens::new(paragraph.full(minimum, None)?, &limits)?
        };
        if failure == TextFailure::Error {
            FitOutcome::Miss(floor.miss(scope, minimum, false))
        } else {
            FitOutcome::Measured(floor)
        }
    } else {
        FitOutcome::Miss(natural.miss(scope, minimum, false))
    };
    if cache {
        shared
            .fitted
            .try_reserve(1)
            .map_err(|_| crate::Error::Render("pathtext assignment allocation failed".into()))?;
        let retained = match &outcome {
            FitOutcome::Measured(pens) => FitOutcome::Measured(pens.plan.clone()),
            FitOutcome::Miss(miss) => FitOutcome::Miss(miss.clone()),
        };
        shared.fitted.insert(limits, retained);
    }
    Ok(outcome)
}

// With fixed boxes and unwrapped prose, the complete pen is affine in
// the block size. Round its sum once, exactly as in line construction.
// Never extrapolate a measured math or scripts box to another size.
enum Evidence {
    Affine(Affine),
    Nondecreasing,
    General,
}

fn evidence(line: &TextLinePlan, request: &TextRequestContext<'_, '_>) -> Result<Evidence> {
    let mut advance = Affine::zero();
    let mut affine = true;
    for object in &line.objects {
        crate::operation::check()?;
        let source = request
            .trial
            .styles
            .and_then(|styles| styles.object(object.span.range().start))
            .expect("placed inline object");
        if source.fixed_advance() {
            advance.add(&object.advance, true)?;
        } else if source.nondecreasing_advance() {
            affine = false;
        } else {
            return Ok(Evidence::General);
        }
    }
    for run in &line.runs {
        crate::operation::check()?;
        let fixed = run.style.as_ref().is_some_and(|s| s.fixed);
        advance.add(
            &scale_design(
                run.design_x_advance,
                run.scale(1.0.into()),
                run.units_per_em,
            )?,
            fixed,
        )?;
    }
    Ok(if ExactRational::ZERO.greater(&advance.em) {
        Evidence::General
    } else if affine {
        Evidence::Affine(advance)
    } else {
        Evidence::Nondecreasing
    })
}
