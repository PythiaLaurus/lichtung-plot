//! Fit one unwrapped visual pen. Ink, leading and local displacements
//! never consume travel. Only a complete advance can miss this assignment.

use super::{
    metric_ceiling, pixels, search, Affine, ExactRational, Exhaustion, PhysicalTextAlignment,
};
use crate::layout::{
    fit::{FitKind, FitOutcome, FitScope, PlanError},
    text::{path::PathUnits, request::bound_capacity, scale_design, TextLinePlan},
    ResolvedTextPlan,
};
use crate::text::{TextAppearance, TextFit, TextRequestContext};
use crate::Result;

pub(crate) struct Line {
    pub(crate) plan: ResolvedTextPlan,
    pub(crate) units: PathUnits,
}

impl Line {
    fn new(plan: ResolvedTextPlan) -> Result<Self> {
        let units = PathUnits::new(&plan)?;
        Ok(Self { plan, units })
    }
}

/// Only a declaration's preferred permitted line is independent of the route.
pub(crate) fn measure(
    request: &TextRequestContext<'_, '_>,
    text: &crate::Text,
    appearance: TextAppearance<'_>,
    available: f64,
    scope: &FitScope,
    shared: &mut Option<ResolvedTextPlan>,
) -> Result<FitOutcome<Line>> {
    let preferred = appearance.theme.get_font_size();
    let (minimum, maximum) = appearance
        .layout
        .and_then(crate::text::TextLayout::get_fit)
        .unwrap_or_else(TextFit::fixed)
        .bounds(preferred)?;
    let target = preferred.clamp(minimum, maximum);
    let capacity = bound_capacity(available, i64::MAX)?;
    let authored = request.authored(text, appearance)?;
    let (bound, display) = authored.bind(request);
    let shape = |size, trace: Option<&std::sync::Arc<super::stability::Stability>>| -> Result<_> {
        crate::operation::checkpoint()?;
        let style = appearance.theme.clone().font_size(size)?;
        let mut trial = bound;
        trial.trial.size_trace = trace;
        let plan = trial
            .plan_text_quanta_scoped(
                display,
                &style,
                i64::MAX,
                PhysicalTextAlignment::Start,
                "pathtext",
                appearance.exact_override,
                appearance
                    .layout
                    .and_then(|r| r.instructions().direction)
                    .unwrap_or_default(),
                scope,
            )
            .map_err(PlanError::into_error)?;
        Ok(plan.without_analysis().with_request(appearance.layout))
    };
    let natural = match shared {
        Some(plan) => plan,
        slot @ None => slot.insert(shape(target, None)?),
    };
    let line = Line::new(natural.clone())?;
    let pen = &natural.lines[0];
    if pen.logical_advance_quanta <= capacity {
        return Ok(FitOutcome::Measured(line));
    }
    drop(line);
    let advance = pixels(pen.logical_advance_quanta);
    if minimum < maximum {
        // A ratio is only a proposal: objects can have absolute components
        // and choose different constructions at the new size.
        let proposal = (target * (available / advance)).clamp(minimum, target);
        let bounds = match evidence(pen, &bound)? {
            Evidence::Affine(advance) => metric_ceiling(minimum, target, |size| {
                let value = advance.at(&ExactRational::design(1, size, 1024)?)?;
                Ok(value.nearest_even_i64("pathtext advance")? <= capacity)
            })?
            .map(|size| (size, Exhaustion::Floor)),
            Evidence::Nondecreasing => Some((proposal, Exhaustion::Floor)),
            Evidence::General => Some((maximum, Exhaustion::Cells)),
        };
        if let Some((upper, exhaustion)) = bounds {
            if let Some(line) = search(minimum, upper, &[proposal], exhaustion, |trace| {
                let candidate = Line::new(shape(trace.size, Some(trace))?)?;
                Ok((candidate.plan.lines[0].logical_advance_quanta <= capacity)
                    .then_some(candidate))
            })? {
                return Ok(FitOutcome::Measured(line));
            }
        }
    }
    Ok(FitOutcome::Miss(scope.failure(FitKind::Text, format!(
        "pathtext advance {advance} does not fit available length {available} CSS px at permitted sizes (minimum {minimum})"
    ))))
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
