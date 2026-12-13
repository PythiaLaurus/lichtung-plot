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

pub(crate) struct Line {
    pub(crate) plan: ResolvedTextPlan,
    pub(crate) units: PathUnits,
    capacity: i64,
}

impl Line {
    fn new(plan: ResolvedTextPlan, capacity: i64) -> Result<Self> {
        let units = PathUnits::new(&plan)?;
        Ok(Self {
            plan,
            units,
            capacity,
        })
    }

    pub(crate) fn fits(&self) -> bool {
        self.plan.lines[0].logical_advance_quanta <= self.capacity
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
    selected: Option<Line>,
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
    fn views(&self, basis: &Line, trace: Option<&Arc<Stability>>, floor: bool) -> Result<Views> {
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
            let units = PathUnits::new(&plan)?;
            let pen = &plan.lines[0];
            if pen.logical_advance_quanta <= basis.capacity {
                return Ok(Some((plan, units)));
            }
            if exhausted && matches!(evidence(pen, candidate)?, Evidence::General) {
                exhausted = false;
            }
            Ok(None)
        })?;
        Ok(Views {
            selected: selected.map(|(plan, units)| Line {
                plan,
                units,
                capacity: basis.capacity,
            }),
            exhausted,
        })
    }

    fn complete(
        &self,
        natural: &Line,
        minimum: f64,
        maximum: f64,
        available: f64,
    ) -> Result<Option<Line>> {
        let target = natural.plan.style.font_size;
        let capacity = natural.capacity;
        let pen = &natural.plan.lines[0];
        let advance = pixels(pen.logical_advance_quanta);
        // A ratio is only a proposal: objects can have absolute components
        // and choose different constructions at the new size.
        let proposal = (target * (available / advance)).clamp(minimum, target);
        let bounds = match evidence(pen, &self.bound)? {
            Evidence::Affine(advance) => metric_ceiling(minimum, target, |size| {
                let value = advance.at(&ExactRational::design(1, size, 1024)?)?;
                Ok(value.nearest_even_i64("pathtext advance")? <= capacity)
            })?
            .map(|size| (size, Exhaustion::Floor)),
            Evidence::Nondecreasing => Some((proposal, Exhaustion::Floor)),
            Evidence::General => Some((maximum, Exhaustion::Cells)),
        };
        let Some((upper, exhaustion)) = bounds else {
            return Ok(None);
        };
        search(minimum, upper, &[proposal], exhaustion, |trace| {
            let candidate = Line::new(self.full(trace.size, Some(trace))?, capacity)?;
            Ok(candidate.fits().then_some(candidate))
        })
    }

    fn fit(
        &self,
        natural: &Line,
        minimum: f64,
        maximum: f64,
        available: f64,
    ) -> Result<Option<Line>> {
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
            if let Some(line) = self.complete(natural, minimum, maximum, available)? {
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
                    measured = Line::new(self.full(trace.size, Some(trace))?, natural.capacity)?;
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
    fitted: std::collections::HashMap<u64, FitOutcome<ResolvedTextPlan>>,
}

/// Use the same unlimited-width display plan as a whole pen. Its lines
/// already include mandatory breaks introduced by inline content.
pub(crate) fn mandatory(
    request: &TextRequestContext<'_, '_>,
    text: &crate::Text,
    appearance: TextAppearance<'_>,
    scope: &FitScope,
    count: usize,
    shared: Option<&mut Shared>,
) -> Result<ResolvedTextPlan> {
    // Only unchanged members of this mapping share the validated plan.
    // Text or layout edits must pass the full checks below.
    if let Some(plan) = shared.as_deref().and_then(|s| s.preferred.as_ref()) {
        return Ok(plan.clone());
    }
    let layout = appearance.layout.unwrap_or(&TextLayout::EMPTY);
    if layout.get_fit().is_some_and(|f| f != TextFit::fixed())
        || layout.get_fit_priority().is_some()
        || layout
            .get_overflow()
            .is_some_and(|o| *o != crate::text::TextOverflow::complete())
    {
        return Err(crate::Error::Data(
            "pathtext line_parts requires fixed size and complete text without ellipsis".into(),
        ));
    }
    let authored = request.authored(text, appearance)?;
    let (bound, display) = authored.bind(request);
    let plan = Paragraph {
        bound,
        display,
        appearance,
        scope,
    }
    .full(appearance.theme.get_font_size(), None)?;
    let lines = plan.lines.len();
    if lines != count {
        return Err(crate::Error::Data(
            format!("pathtext line_parts: {count} assignments for {lines} mandatory lines").into(),
        ));
    }
    if line_limit(layout).is_some_and(|limit| lines > limit) {
        return Err(scope
            .failure(
                FitKind::Text,
                "pathtext mandatory lines exceed the line cap",
            )
            .into_error());
    }
    if let Some(shared) = shared {
        shared.preferred = Some(plan.clone());
    }
    Ok(plan)
}

pub(crate) fn require_advance(line: &TextLinePlan, available: f64, scope: &FitScope) -> Result<()> {
    if line.logical_advance_quanta > bound_capacity(available, i64::MAX)? {
        return Err(scope
            .failure(
                FitKind::Text,
                format!(
                    "pathtext advance {} exceeds available length {available} CSS px",
                    pixels(line.logical_advance_quanta)
                ),
            )
            .into_error());
    }
    Ok(())
}

pub(crate) fn measure(
    request: &TextRequestContext<'_, '_>,
    text: &crate::Text,
    appearance: TextAppearance<'_>,
    available: f64,
    scope: &FitScope,
    shared: Option<&mut Shared>,
) -> Result<FitOutcome<Line>> {
    let preferred = appearance.theme.get_font_size();
    let layout = appearance.layout.unwrap_or(&TextLayout::EMPTY);
    let fit = layout.get_fit().unwrap_or_else(TextFit::fixed);
    let (minimum, maximum) = fit.bounds(preferred)?;
    let target = preferred.clamp(minimum, maximum);
    let capacity = bound_capacity(available, i64::MAX)?;
    let cache = shared.is_some()
        && (fit.get_grouping() == crate::text::TextFitGrouping::Uniform
            || policy(layout).is_some());
    let mut local = Shared::default();
    let shared = shared.unwrap_or(&mut local);
    let key = available.to_bits();
    let no_lines = line_limit(layout) == Some(0);
    if let Some(natural) = &shared.preferred {
        if !no_lines && natural.lines[0].logical_advance_quanta <= capacity {
            return Ok(FitOutcome::Measured(Line::new(natural.clone(), capacity)?));
        }
        if let Some(previous) = shared.fitted.get(&key) {
            return Ok(match previous {
                FitOutcome::Measured(plan) => {
                    FitOutcome::Measured(Line::new(plan.clone(), capacity)?)
                }
                FitOutcome::Miss(miss) => FitOutcome::Miss(miss.clone()),
            });
        }
    }
    let authored = request.authored(text, appearance)?;
    let (bound, display) = authored.bind(request);
    let paragraph = Paragraph {
        bound,
        display,
        appearance,
        scope,
    };
    let natural = match &mut shared.preferred {
        Some(plan) => plan,
        slot @ None => slot.insert(paragraph.full(target, None)?),
    };
    let line = Line::new(natural.clone(), capacity)?;
    if no_lines {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::Text,
            "pathtext cannot fit a single line under a zero line cap",
        )));
    }
    if line.fits() {
        return Ok(FitOutcome::Measured(line));
    }
    if cache {
        shared
            .fitted
            .try_reserve(1)
            .map_err(|_| crate::Error::Render("pathtext assignment allocation failed".into()))?;
    }
    let selected = paragraph.fit(&line, minimum, maximum, available)?;
    let selected = if selected.is_none()
        && layout
            .get_overflow()
            .is_some_and(|o| o.get_failure() == crate::text::TextFailure::Clip)
    {
        // A terminal clip keeps the original pen at the floor, never a
        // failed marker trial. Capacity stays attached for joint selection.
        Some(if target.to_bits() == minimum.to_bits() {
            line
        } else {
            Line::new(paragraph.full(minimum, None)?, capacity)?
        })
    } else {
        selected
    };
    if let Some(selected) = selected {
        if cache {
            shared
                .fitted
                .insert(key, FitOutcome::Measured(selected.plan.clone()));
        }
        return Ok(FitOutcome::Measured(selected));
    }
    let advance = pixels(natural.lines[0].logical_advance_quanta);
    let views = if policy(layout).is_some() {
        "; no nonempty ellipsis view fits"
    } else {
        ""
    };
    let miss = scope.failure(FitKind::Text, format!(
        "pathtext advance {advance} does not fit available length {available} CSS px at permitted sizes (minimum {minimum}){views}"
    ));
    if cache {
        shared.fitted.insert(key, FitOutcome::Miss(miss.clone()));
    }
    Ok(FitOutcome::Miss(miss))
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
