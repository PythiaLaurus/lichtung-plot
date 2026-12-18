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
    text::{
        ellipsis, path::PathUnits, request::bound_capacity, scale_design, DisplayFragment,
        TextLinePlan,
    },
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
    // First overlong pen, or the pen that could not be abbreviated.
    failed: Option<usize>,
    pub(crate) duplicate: bool,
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
        let failed = plan
            .lines
            .iter()
            .zip(limits.0.iter())
            .position(|(line, limit)| line.logical_advance_quanta > limit.capacity);
        Ok(Self {
            failed,
            duplicate: false,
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

    fn fits(&self) -> bool {
        !self.over_cap() && self.failed.is_none()
    }

    pub(crate) fn mapped(&self) -> bool {
        self.limits.mapped()
    }

    pub(crate) fn hidden(&self) -> bool {
        self.duplicate
            || (!self.fits()
                && self
                    .plan
                    .request
                    .as_ref()
                    .and_then(TextLayout::get_overflow)
                    .is_some_and(|o| o.get_failure() == crate::text::TextFailure::Hide))
    }

    fn exhausted(&self, request: &TextRequestContext<'_, '_>) -> Result<bool> {
        for (line, limit) in self.plan.lines.iter().zip(self.limits.0.iter()) {
            if line.logical_advance_quanta > limit.capacity
                && !matches!(evidence(line, request)?, Evidence::General)
            {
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
        let i = self.failed.expect("overlong pen");
        let line = &self.plan.lines[i];
        let limit = self.limits.0[i];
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

/// Join just the selected replacements. Intervening bytes include all
/// unchanged lines and the exact original mandatory separators.
#[derive(Default)]
struct Display {
    text: String,
    map: Vec<DisplayFragment>,
    cursor: usize,
}

impl Display {
    fn retain_to(&mut self, source: &str, end: usize) -> Result<()> {
        if self.cursor < end {
            let range = self.cursor..end;
            let start = self.text.len();
            crate::data::source::reserve_source_string(&mut self.text, range.len())?;
            self.text.push_str(&source[range.clone()]);
            crate::data::source::reserve_source(&mut self.map, 1)?;
            self.map.push(DisplayFragment {
                display: start..self.text.len(),
                original: Some(range),
            });
        }
        self.cursor = end;
        Ok(())
    }

    fn replace(
        &mut self,
        source: &str,
        range: std::ops::Range<usize>,
        text: &str,
        map: Vec<DisplayFragment>,
    ) -> Result<()> {
        self.retain_to(source, range.start)?;
        let start = self.text.len();
        crate::data::source::reserve_source_string(&mut self.text, text.len())?;
        self.text.push_str(text);
        crate::data::source::reserve_source(&mut self.map, map.len())?;
        self.map.extend(map.into_iter().map(|mut part| {
            part.display = start + part.display.start..start + part.display.end;
            part
        }));
        self.cursor = range.end;
        Ok(())
    }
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
                TextAppearance {
                    theme: &style,
                    ..self.appearance
                },
                i64::MAX,
                PhysicalTextAlignment::Start,
                "pathtext",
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

    // Single pens, individual mandatory lines and continued paragraphs
    // visit the same candidates, with styles indexed in the original source.
    fn abbreviate<T>(
        &self,
        line: &TextLinePlan,
        trace: &Arc<Stability>,
        mut measure: impl FnMut(ResolvedTextPlan, &TextRequestContext<'_, '_>) -> Result<Option<T>>,
    ) -> Result<Option<(T, Vec<DisplayFragment>)>> {
        let layout = self.appearance.layout.expect("marked request");
        ellipsis::abbreviate(
            &self.bound,
            ellipsis::Passage::line(self.display, line),
            layout,
            policy(layout).expect("ellipsis"),
            |candidate, view, direction| {
                // Neither a neighbouring pen nor padding makes an empty
                // display a legal replacement for this line.
                if view.chars().all(ellipsis::bidi_control) {
                    return Ok(None);
                }
                let plan = self.shape(candidate, view, direction, trace.size, Some(trace))?;
                measure(plan, candidate)
            },
        )
    }

    /// Replace the pens only after every required view succeeds. On a
    /// miss, return whether this same line excludes all larger sizes.
    fn try_views(
        &self,
        basis: &mut Pens,
        trace: Option<&Arc<Stability>>,
        floor: bool,
    ) -> Result<bool> {
        let Some(first) = basis.failed else {
            return Ok(false);
        };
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
        let mut block = Display::default();
        for index in first..basis.plan.lines.len() {
            let line = &basis.plan.lines[index];
            let limit = basis.limits.0[index];
            if line.logical_advance_quanta <= limit.capacity {
                continue;
            }
            // A floor proof must belong to the very line which has no
            // legal view. A different pen can become short enough to keep.
            let mut exhausted = floor
                && policy.position != TextElision::Middle
                && !matches!(evidence(line, &self.bound)?, Evidence::General);
            let choice = self
                .abbreviate(line, trace, |plan, candidate| {
                    let [pen] = plan.lines.as_slice() else {
                        return Err(crate::Error::Data(
                            "pathtext ellipsis marker cannot introduce a mandatory break".into(),
                        ));
                    };
                    let units = PathUnits::for_line(pen, size, false)?;
                    if pen.logical_advance_quanta <= limit.capacity {
                        return Ok(Some((plan.without_analysis(), units)));
                    }
                    if exhausted && matches!(evidence(pen, candidate)?, Evidence::General) {
                        exhausted = false;
                    }
                    Ok(None)
                })
                .map_err(|e| limit.context(index, e))?;
            let Some(((plan, units), map)) = choice else {
                basis.failed = Some(index);
                return Ok(exhausted);
            };
            if basis.plan.lines.len() == 1 {
                basis.plan = plan.with_display(self.display, map)?;
                basis.units[0] = units;
                basis.failed = None;
                return Ok(false);
            }
            block.replace(self.display, line.source_span.range(), &plan.source, map)?;
        }
        // All independent decisions succeeded. Shape the combined display
        // once to freeze global clusters, inline coverage and line metrics.
        block.retain_to(self.display, self.display.len())?;
        let mut request = self.bound;
        let styles = request
            .trial
            .styles
            .map(|s| s.view(&block.text, &block.map))
            .transpose()?;
        request.trial.styles = styles.as_ref();
        request.trial.paragraph_bases = Some(&basis.plan.lines);
        let plan = self
            .shape(
                &request,
                &block.text,
                TextDirection::Auto,
                size,
                Some(trace),
            )?
            .without_analysis()
            .with_display(self.display, block.map)?;
        let selected = Pens::new(plan, &basis.limits)?;
        if selected.fits() {
            *basis = selected;
        } else {
            basis.failed = selected.failed;
        }
        Ok(false)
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

    fn fit(&self, mut natural: Pens, minimum: f64, maximum: f64) -> Result<Pens> {
        let target = natural.plan.style.font_size;
        let layout = self.appearance.layout.unwrap_or(&TextLayout::EMPTY);
        let marked = policy(layout);
        let fixed = minimum.to_bits() == maximum.to_bits();
        if marked.is_some()
            && (fixed || layout.get_fit_priority() == Some(TextFitPriority::PreferredSizeFirst))
        {
            self.try_views(&mut natural, None, false)?;
            if natural.fits() || fixed {
                return Ok(natural);
            }
        }
        if minimum < maximum {
            if let Some(pens) = self.complete(&natural, minimum, maximum)? {
                return Ok(pens);
            }
        }
        let Some(policy) = marked else {
            return Ok(natural);
        };
        // No complete size fits. Preserve the actual unmarked floor pens
        // and the line that failed, even if interior cells must be visited.
        let mut fallback = None;
        let selected = search(minimum, maximum, &[target], Exhaustion::Cells, |trace| {
            let floor = trace.size.to_bits() == minimum.to_bits();
            // The certificate must cover which original lines need views
            // as well as any measured endpoint weights used by Middle.
            let plan = if trace.size.to_bits() == target.to_bits()
                && policy.position != TextElision::Middle
                && !natural.limits.mapped()
            {
                natural.plan.clone()
            } else {
                self.full(trace.size, Some(trace))?
            };
            let mut pens = Pens::new(plan, &natural.limits)?;
            let exhausted = self.try_views(&mut pens, Some(trace), floor)?;
            if exhausted || pens.fits() {
                return Ok(Some(pens));
            }
            if floor {
                fallback = Some(pens);
            }
            Ok(None)
        })?;
        Ok(selected
            .or(fallback)
            .expect("search visits the floor on exhaustion"))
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
    if layout.get_frame().is_some() {
        return Err(crate::Error::Data(
            "TextFrame requires a rectangular text block; pathtext follows a carrier".into(),
        ));
    }
    let failure = layout
        .get_overflow()
        .map_or(TextFailure::Error, crate::text::TextOverflow::get_failure);
    if limits.mapped() && failure == TextFailure::Visible {
        return Err(crate::Error::Data(
            "pathtext line_parts requires Error, Hide or Clip overflow".into(),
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
        natural
    } else {
        paragraph.fit(natural, minimum, maximum)?
    };
    let outcome = if selected.fits() {
        FitOutcome::Measured(selected)
    } else if limits.mapped() || failure == TextFailure::Clip {
        // Keep the actual failing line for diagnostics. For mapped Hide,
        // validate the floor pens on their carriers before discarding them.
        let floor = if selected.plan.style.font_size.to_bits() == minimum.to_bits() {
            selected
        } else {
            Pens::new(paragraph.full(minimum, None)?, &limits)?
        };
        if failure == TextFailure::Error {
            FitOutcome::Miss(floor.miss(scope, minimum, false))
        } else {
            FitOutcome::Measured(floor)
        }
    } else {
        FitOutcome::Miss(selected.miss(scope, minimum, false))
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
