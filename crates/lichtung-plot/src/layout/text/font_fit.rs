//! Local font fitting over certified metric cells, never a sampled-size quota.

pub(crate) mod path;
pub(crate) mod stability;
#[cfg(test)]
mod tests;

use super::{ExactRational, PhysicalTextAlignment, ResolvedTextPlan, TextPlanError};
use crate::layout::fit::{FitOutcome, FitScope};
use crate::text::TextAppearance;
use crate::{
    text::{TextFailure, TextFitPriority, TextOverflow},
    theme::TextTheme,
    Error,
};
use std::sync::Arc;

/// The original preferred appearance and assignment are distinct from the
/// selected font size and display. They also make actual-group remeasurement
/// independent of formatters and source callbacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FitInput {
    pub(crate) appearance: TextTheme,
    pub(crate) width: i64,
    pub(crate) exact_override: bool,
    pub(crate) height: Option<i64>,
    tick: Option<crate::layout::panel::TickConstraint>,
    pub(crate) padding: Option<crate::layout::Insets>,
    contrast_role: Option<bool>,
}

#[expect(
    clippy::too_many_lines,
    reason = "the single local transaction orders complete/marked size programs, their certified exclusions and terminal floor handling"
)]
pub(crate) fn measure(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &str,
    appearance: TextAppearance<'_>,
    width: i64,
    alignment: PhysicalTextAlignment,
    owner: &str,
    scope: &FitScope,
) -> Result<FitOutcome<ResolvedTextPlan>, Error> {
    let request = appearance.layout.expect("font fit request");
    let policy = request.instructions().fit.expect("font fit policy");
    let preferred = appearance.theme.get_font_size();
    let (minimum, maximum) = policy.bounds(preferred)?;
    let permitted = preferred.clamp(minimum, maximum);
    let mut complete = complete_request(request);
    complete.edit_instructions().fit = None;
    let mut marked = request.clone();
    marked.edit_instructions().fit = None;
    if let Some(overflow) = marked.edit_instructions().overflow.as_mut() {
        overflow.failure = TextFailure::Error;
    }
    let priority = request.instructions().fit_priority.unwrap_or_default();
    let ellipsis = request
        .instructions()
        .overflow
        .as_ref()
        .and_then(|overflow| overflow.ellipsis.as_ref());
    // The basis estimates glyph slopes, not the size-independent CSS insets.
    // BoundsEvidence and each real trial resolve the frame at their own size.
    let mut basis_request = complete.clone().clear_frame();
    let instructions = basis_request.edit_instructions();
    instructions.bounds = None;
    instructions.orientation = None;
    instructions.wrapping = Some(crate::text::TextWrapping::NoSoftWrap);
    // A synthetic 1px trial can demand an impossible variant for an
    // authored absolute length (e.g. a wide accent above a 6bp space).
    // Use the permitted size for boxes; evidence still uses design units.
    let basis_size = if theme
        .trial
        .styles
        .is_some_and(super::inline::Styles::has_objects)
    {
        permitted
    } else {
        1.0
    };
    let basis_style = appearance.theme.clone().font_size(basis_size)?;
    let basis_appearance = theme.theme.clone();
    let mut basis_theme = crate::text::TextRequestContext {
        theme: &basis_appearance,
        ..*theme
    };
    basis_theme.trial.height = None;
    basis_theme.trial.tick = None;
    basis_theme.trial.size_trace = None;
    basis_theme.trial.padding = None;
    let basis = match super::request::measure_current(
        &basis_theme,
        source,
        TextAppearance {
            theme: &basis_style,
            layout: Some(&basis_request),
            ..appearance
        },
        i64::MAX,
        alignment,
        owner,
        scope,
    )? {
        FitOutcome::Measured(plan) => plan,
        FitOutcome::Miss(miss) => return Ok(FitOutcome::Miss(miss)),
    };
    let evidence = BoundsEvidence::new(
        &basis,
        theme.text.prepared_font_environment()?,
        appearance,
        theme.trial.styles.is_some(),
    )
    .map_err(metric_error)?;
    let selected =
        |layout: &crate::text::TextLayout, trace: &Arc<stability::Stability>| -> Result<_, Error> {
            crate::operation::checkpoint()?;
            let style = appearance.theme.clone().font_size(trace.size)?;
            let trial_appearance = theme.theme.clone();
            let mut trial = crate::text::TextRequestContext {
                theme: &trial_appearance,
                ..*theme
            };
            trial.trial.size_trace = Some(trace);
            let outcome = super::request::measure_unfitted(
                &trial,
                source,
                TextAppearance {
                    theme: &style,
                    layout: Some(layout),
                    ..appearance
                },
                width,
                alignment,
                owner,
                scope,
            )?;
            Ok(match outcome {
                FitOutcome::Measured(plan) => Some(plan),
                FitOutcome::Miss(_) => None,
            })
        };
    let finish = |mut plan: ResolvedTextPlan| -> Result<_, Error> {
        // The selected glyphs are enough for capture. Do not keep trial analyses
        // (and their failed-size certificates) alive as an all-candidate cache.
        plan.1 = None;
        plan.payload_mut().fit_input = Some(Arc::new(FitInput {
            appearance: appearance.theme.clone(),
            width,
            exact_override: appearance.exact_override,
            height: theme.trial.height,
            tick: theme.trial.tick,
            padding: theme.trial.padding.cloned(),
            // These references identify deliberate appearance owners, never
            // equality inferred from equal current glyphs or preferred sizes.
            contrast_role: if std::ptr::eq(
                appearance.theme,
                theme
                    .typography
                    .get_annotations()
                    .get_contrast()
                    .get_light(),
            ) {
                Some(true)
            } else if std::ptr::eq(
                appearance.theme,
                theme.typography.get_annotations().get_contrast().get_dark(),
            ) {
                Some(false)
            } else {
                None
            },
        }));
        Ok(FitOutcome::Measured(plan.with_request(Some(request))))
    };
    if priority == TextFitPriority::PreferredSizeFirst && ellipsis.is_some() {
        if let Some(plan) = selected(
            &marked,
            &Arc::new(stability::Stability::new(permitted, minimum)),
        )? {
            return finish(plan);
        }
    }
    for layout in std::iter::once(&complete).chain(ellipsis.map(|_| &marked)) {
        let Some(ceiling) = evidence.ceiling(
            layout,
            width,
            minimum,
            maximum,
            theme,
            layout
                .instructions()
                .overflow
                .as_ref()
                .is_none_or(|overflow| overflow.ellipsis.is_none()),
        )?
        else {
            continue;
        };
        let target = permitted.min(ceiling);
        let edges = super::frame::Edges::at(theme.theme, layout, target)?;
        let horizontal = pixels(edges.horizontal()?);
        let mut proposal = target;
        if basis.width() > 0.0 {
            proposal = proposal.min(basis_size * ((pixels(width) - horizontal) / basis.width()));
        }
        if let Some(height) = layout
            .instructions()
            .bounds
            .and_then(|bounds| bounds.height)
        {
            proposal = proposal
                .min(basis_size * ((height.get() - pixels(edges.vertical()?)) / basis.height()));
        }
        if let Some(width) = layout.instructions().bounds.and_then(|bounds| bounds.width) {
            if basis.width() > 0.0 {
                proposal = proposal.min(basis_size * ((width.get() - horizontal) / basis.width()));
            }
        }
        proposal = proposal.clamp(minimum, ceiling);
        if let Some(plan) = search(
            minimum,
            ceiling,
            &[target, proposal],
            Exhaustion::Cells,
            |trace| selected(layout, trace),
        )? {
            return finish(plan);
        }
    }
    let style = appearance.theme.clone().font_size(minimum)?;
    let mut terminal = request.clone();
    terminal.edit_instructions().fit = None;
    let outcome = super::request::measure_unfitted(
        theme,
        source,
        TextAppearance {
            theme: &style,
            layout: Some(&terminal),
            ..appearance
        },
        width,
        alignment,
        owner,
        scope,
    )?;
    match outcome {
        FitOutcome::Measured(plan) => finish(plan),
        FitOutcome::Miss(miss) => Ok(FitOutcome::Miss(miss)),
    }
}

#[derive(Clone, Copy)]
enum Exhaustion {
    Cells,
    /// Every contributing metric is proven nondecreasing.
    Floor,
}

/// Try real assignments before walking the remaining certified metric cells.
/// Only the caller's spatial predicate may return `None`; errors are fatal.
fn search<T>(
    minimum: f64,
    ceiling: f64,
    proposals: &[f64],
    exhaustion: Exhaustion,
    mut measure: impl FnMut(&Arc<stability::Stability>) -> Result<Option<T>, Error>,
) -> Result<Option<T>, Error> {
    let mut trace = Arc::new(stability::Stability::new(ceiling, minimum));
    if let Some(plan) = measure(&trace)? {
        return Ok(Some(plan));
    }
    for (i, &size) in proposals.iter().enumerate() {
        if size < ceiling && size > minimum && !proposals[..i].contains(&size) {
            if let Some(plan) = measure(&Arc::new(stability::Stability::new(size, minimum)))? {
                return Ok(Some(plan));
            }
        }
    }
    if minimum < ceiling {
        if let Some(plan) = measure(&Arc::new(stability::Stability::new(minimum, minimum)))? {
            return Ok(Some(plan));
        }
    }
    if matches!(exhaustion, Exhaustion::Floor) {
        return Ok(None);
    }
    loop {
        let lower = trace.lower().map_err(Error::from)?;
        if lower <= minimum {
            return Ok(None);
        }
        // Every observed metric or capacity comparison is unchanged
        // on [lower,size]. Visit its represented predecessor.
        let size = f64::from_bits(lower.to_bits() - 1);
        if size <= minimum {
            return Ok(None);
        }
        trace = Arc::new(stability::Stability::new(size, minimum));
        if let Some(plan) = measure(&trace)? {
            return Ok(Some(plan));
        }
    }
}

/// In a mixed paragraph the unit-size ink of a fixed run is not a slope.
/// Retain independent lower bounds from the faces actually used, and exact
/// affine full-line advances for cases where a soft break is unavailable.
#[derive(Default)]
struct InlineEvidence {
    advances: Vec<Affine>,
    heights: Vec<Affine>,
    spans: Vec<Affine>,
}

struct Affine {
    em: ExactRational,
    px: ExactRational,
}

impl Affine {
    fn zero() -> Self {
        Self {
            em: ExactRational::ZERO,
            px: ExactRational::ZERO,
        }
    }

    fn add(&mut self, value: &ExactRational, fixed: bool) -> Result<(), TextPlanError> {
        let part = if fixed { &mut self.px } else { &mut self.em };
        *part = part.add(value, "inline fit evidence")?;
        Ok(())
    }

    fn at(&self, factor: &ExactRational) -> Result<ExactRational, TextPlanError> {
        self.em
            .multiply(factor)?
            .add(&self.px, "inline fit evidence")
    }
}

impl InlineEvidence {
    fn new(basis: &ResolvedTextPlan) -> Result<Self, TextPlanError> {
        let mut evidence = Self::default();
        for line in &basis.lines {
            let mut advance = Affine::zero();
            let prose = line
                .runs
                .iter()
                .map(|run| (run, basis.source.as_str(), true));
            let atoms = line
                .objects
                .iter()
                .flat_map(|o| o.runs.iter())
                // Selected variants and part counts can change with rounding
                // and absolute lengths. A trial's part is not a global floor.
                .filter(|fragment| fragment.construction.is_none())
                .map(|fragment| (&fragment.run, fragment.source.display.as_str(), false));
            for (run, source, ordinary) in prose.chain(atoms) {
                let scale = run.scale(1.0.into());
                let fixed = run.style.as_ref().is_some_and(|style| style.fixed);
                let design = |value| super::scale_design(value, scale, run.units_per_em);
                // A fraction or a script pair doesn't advance by the sum
                // of its leaves. Their individual ink/face bounds still apply.
                if ordinary {
                    advance.add(&design(run.design_x_advance)?, fixed)?;
                }
                if source[run.source_span.range()]
                    .chars()
                    .any(|ch| !crate::text::is_nonpainting_control(ch))
                {
                    // Wrapping can change control association, not the selected
                    // face of an ordinary source unit. Shifts cannot shrink
                    // the single face's nominal interval.
                    let height = i64::from(run.design_ascender).max(0)
                        - i64::from(run.design_descender).min(0);
                    let mut metric = Affine::zero();
                    metric.add(&design(height)?, fixed)?;
                    crate::data::source::reserve_source(&mut evidence.heights, 1)?;
                    evidence.heights.push(metric);
                }
                let mut pen = ExactRational::ZERO;
                let mut edges: Option<(ExactRational, ExactRational)> = None;
                for glyph in &run.glyphs {
                    if let Some(ink) = glyph.design_ink {
                        let origin =
                            pen.add(&design(glyph.design_x_offset.into())?, "ideal origin")?;
                        let left = origin.add(&design(ink.x_min.into())?, "ideal edge")?;
                        let right = origin.add(&design(ink.x_max.into())?, "ideal edge")?;
                        edges = Some(match edges {
                            Some((a, b)) => (a.min(left), b.max(right)),
                            None => (left, right),
                        });
                    }
                    pen = pen.add(&design(glyph.design_x_advance.into())?, "ideal advance")?;
                }
                if let Some((left, right)) = edges {
                    let mut span = Affine::zero();
                    span.add(&right.add(&left.negated()?, "ideal span")?, fixed)?;
                    crate::data::source::reserve_source(&mut evidence.spans, 1)?;
                    evidence.spans.push(span);
                }
            }
            if line.objects.is_empty() && !ExactRational::ZERO.greater(&advance.em) {
                crate::data::source::reserve_source(&mut evidence.advances, 1)?;
                evidence.advances.push(advance);
            }
        }
        Ok(evidence)
    }

    fn maximum(values: &[Affine], factor: &ExactRational) -> Result<ExactRational, TextPlanError> {
        values
            .iter()
            .try_fold(ExactRational::ZERO, |a, b| Ok(a.max(b.at(factor)?)))
    }
}

/// Optimistic, exact design-space lower bounds prune only proven nonfits.
/// Rounded glyph origins move an ideal full-line ink span by at most one
/// quantum. A zero nominal lower bound is valid evidence, not a bad face.
struct BoundsEvidence {
    inline: Option<InlineEvidence>,
    width: ExactRational,
    metric: ExactRational,
    paragraphs: usize,
    unbreakable: bool,
}
impl BoundsEvidence {
    fn new(
        basis: &ResolvedTextPlan,
        environment: &crate::font::canonical::PreparedFontEnvironment,
        appearance: TextAppearance<'_>,
        styled: bool,
    ) -> Result<Self, TextPlanError> {
        let inline = styled.then(|| InlineEvidence::new(basis)).transpose()?;
        let mut width = ExactRational::ZERO;
        for line in basis.lines.iter().filter(|_| !styled) {
            let mut pen_x = ExactRational::ZERO;
            let mut pen_y = ExactRational::ZERO;
            let mut ink: Option<super::ExactInk> = None;
            for run in &line.runs {
                for glyph in &run.glyphs {
                    if let Some(design) = glyph.design_ink {
                        let x = pen_x.add(
                            &ExactRational::design(
                                glyph.design_x_offset.into(),
                                1.0,
                                run.units_per_em,
                            )?,
                            "ideal glyph",
                        )?;
                        let y = pen_y.add(
                            &ExactRational::design(
                                glyph.design_y_offset.into(),
                                1.0,
                                run.units_per_em,
                            )?,
                            "ideal glyph",
                        )?;
                        let next =
                            super::exact_glyph_ink(design, 0, 0, 1.0.into(), run.units_per_em)?
                                .translated(&x, &y)?;
                        ink = Some(match ink {
                            Some(current) => current.union(next),
                            None => next,
                        });
                    }
                    pen_x = pen_x.add(
                        &ExactRational::design(
                            glyph.design_x_advance.into(),
                            1.0,
                            run.units_per_em,
                        )?,
                        "ideal pen",
                    )?;
                    pen_y = pen_y.add(
                        &ExactRational::design(
                            glyph.design_y_advance.into(),
                            1.0,
                            run.units_per_em,
                        )?,
                        "ideal pen",
                    )?;
                }
            }
            if let Some(ink) = ink {
                width = width.max(ink.right.add(&ink.left.negated()?, "ideal span")?);
            }
        }
        let metric = if styled {
            ExactRational::ZERO
        } else {
            nominal_height_evidence(environment, &basis.source, appearance)?
        };
        let mut unbreakable = true;
        if let Some(analysis) = &basis.1 {
            for paragraph in &analysis.paragraphs {
                unbreakable &= super::legal_line_breaks_at_graphemes(
                    &basis.source[paragraph.span.range()],
                    &paragraph.grapheme_ends,
                )?
                .len()
                    <= 1;
            }
        }
        Ok(Self {
            inline,
            width,
            metric,
            paragraphs: basis.lines.len(),
            unbreakable,
        })
    }
    fn span(&self, factor: &ExactRational, no_wrap: bool) -> Result<ExactRational, TextPlanError> {
        let ink = if let Some(inline) = &self.inline {
            InlineEvidence::maximum(&inline.spans, factor)?
        } else {
            self.width.multiply(factor)?
        }
        .add(&ExactRational::Small(-1, 1), "ideal span error")?;
        if let Some(inline) = self.inline.as_ref().filter(|_| !no_wrap) {
            return Ok(ink.max(InlineEvidence::maximum(&inline.advances, factor)?));
        }
        Ok(ink)
    }

    fn ceiling(
        &self,
        request: &crate::text::TextLayout,
        width: i64,
        minimum: f64,
        maximum: f64,
        theme: &crate::text::TextRequestContext<'_, '_>,
        complete: bool,
    ) -> Result<Option<f64>, Error> {
        let bounds = request.instructions().bounds;
        if bounds.and_then(|bounds| bounds.lines) == Some(0)
            || (complete
                && bounds
                    .and_then(|bounds| bounds.lines)
                    .is_some_and(|lines| lines < self.paragraphs))
        {
            return Ok(None);
        }
        let possible = |size: f64| -> Result<bool, TextPlanError> {
            let factor = ExactRational::design(1, size, 1024)?;
            let edges = super::frame::Edges::at(theme.theme, request, size)?;
            // A reached marker can introduce a different face. Do not admit it
            // early, or use the original source's nominal floor for marked views.
            let metric = if !complete {
                ExactRational::ZERO
            } else if let Some(inline) = &self.inline {
                InlineEvidence::maximum(&inline.heights, &factor)?
            } else {
                self.metric.multiply(&factor)?
            }
            .multiply(&ExactRational::new(
                if complete {
                    i128::try_from(self.paragraphs)
                        .map_err(|_| TextPlanError::Arithmetic("font fit paragraph count"))?
                } else {
                    1
                },
                1,
            )?)?;
            let metric = metric.add(
                &ExactRational::Small(edges.vertical()?.into(), 1),
                "frame height",
            )?;
            if request.instructions().orientation.is_none()
                && theme
                    .trial
                    .height
                    .is_some_and(|height| metric.greater(&ExactRational::Small(height.into(), 1)))
            {
                return Ok(false);
            }
            if let Some(height) = bounds.and_then(|bounds| bounds.height) {
                if metric.greater(&ExactRational::design(
                    1,
                    height.get().max(f64::from_bits(1)),
                    1,
                )?) || height.get() == 0.0
                {
                    return Ok(false);
                }
            }
            let no_wrap = request.get_wrapping() == Some(crate::text::TextWrapping::NoSoftWrap);
            let full_span = complete
                && (self.unbreakable
                    || bounds.and_then(|b| b.lines) == Some(self.paragraphs)
                    || no_wrap);
            if request.get_frame().is_some() || full_span {
                let span = if full_span {
                    self.span(&factor, no_wrap)?
                } else {
                    ExactRational::ZERO
                };
                let span = span.add(
                    &ExactRational::Small(edges.horizontal()?.into(), 1),
                    "frame width",
                )?;
                if let Some(bound) = bounds.and_then(|bounds| bounds.width) {
                    let limit = if bound.get() == 0.0 {
                        ExactRational::ZERO
                    } else {
                        ExactRational::design(1, bound.get(), 1)?
                    };
                    if span.greater(&limit) {
                        return Ok(false);
                    }
                }
                if request.instructions().orientation.is_none()
                    && span.greater(&ExactRational::new(width.into(), 1)?)
                {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        metric_ceiling(minimum, maximum, possible)
    }
}

/// Bisect a proven monotone bound, never an arbitrary layout predicate.
fn metric_ceiling(
    minimum: f64,
    maximum: f64,
    possible: impl Fn(f64) -> Result<bool, TextPlanError>,
) -> Result<Option<f64>, Error> {
    if !possible(minimum).map_err(metric_error)? {
        return Ok(None);
    }
    if possible(maximum).map_err(metric_error)? {
        return Ok(Some(maximum));
    }
    let mut lo = minimum.to_bits();
    let mut hi = maximum.to_bits();
    while hi - lo > 1 {
        let middle = lo + (hi - lo) / 2;
        if possible(f64::from_bits(middle)).map_err(metric_error)? {
            lo = middle;
        } else {
            hi = middle;
        }
    }
    Ok(Some(f64::from_bits(lo)))
}

/// Closed over this actual source's selected units, discretionary hyphen and
/// possible primary-only empty/control lines, not every candidate in the stack
/// or previously admitted source. Every participating face contributes, even 0.
fn nominal_height_evidence(
    environment: &crate::font::canonical::PreparedFontEnvironment,
    source: &str,
    appearance: TextAppearance<'_>,
) -> Result<ExactRational, TextPlanError> {
    use crate::font::canonical::{selection_units, ScalarFaceSelection};
    let pair = environment
        .prepared_pair(
            appearance.theme.get_stack(),
            appearance.theme.get_weight().into(),
        )?
        .ok_or(TextPlanError::MissingPreparedPair)?;
    let mut metric: Option<ExactRational> = None;
    let mut include = |identity| -> Result<(), TextPlanError> {
        let metrics = environment.face_metrics(identity)?;
        let height = i64::from(metrics.ascender).max(0) - i64::from(metrics.descender).min(0);
        let next = ExactRational::design(height, 1.0, metrics.units_per_em)?;
        metric = Some(metric.take().map_or(next.clone(), |prior| prior.min(next)));
        Ok(())
    };
    for unit in selection_units(source) {
        for scalar in unit.chars() {
            if let ScalarFaceSelection::Face(identity) = pair.selection_for_unit(unit, scalar)? {
                include(identity)?;
            }
        }
    }
    if source.contains('\u{ad}') {
        if let ScalarFaceSelection::Face(identity) = pair.selection_for_unit("-", '-')? {
            include(identity)?;
        }
    }
    if source.chars().any(crate::text::is_nonpainting_control)
        || super::mandatory_paragraph_seeds(source)?
            .iter()
            .any(|seed| seed.span.range().is_empty())
    {
        include(pair.primary)?;
    }
    Ok(metric.unwrap_or(ExactRational::ZERO))
}
fn metric_error(error: TextPlanError) -> Error {
    Error::from(error).with_prefix("font fit metric evidence")
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the actual assignment is represented in canonical text quanta"
)]
fn pixels(value: i64) -> f64 {
    value as f64 / 1024.0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GroupMember {
    source: crate::Text,
    input: Arc<FitInput>,
    request: crate::text::TextLayout,
}

/// Original role and permission survive local selection. Preferred sizes
/// and content may differ within a role; the other appearance fields may not.
struct Participant<'a> {
    style: &'a TextTheme,
    contrast: Option<bool>,
    fit: crate::text::TextFit,
    selected: f64,
}

impl Participant<'_> {
    fn same_role(&self, other: &Self) -> bool {
        let (a, b) = (self.style, other.style);
        self.contrast == other.contrast
            && a.get_stack() == b.get_stack()
            && a.get_color() == b.get_color()
            && a.get_weight() == b.get_weight()
            && a.get_line_height().to_bits() == b.get_line_height().to_bits()
    }
}

struct UniformGroup {
    indices: Vec<usize>,
    minimum: f64,
    maximum: f64,
    target: f64,
}

/// The caller supplies exactly one actual owner and excludes ineligible
/// occurrences. Only remeasurement depends on the kind of assignment.
fn uniform_group<'a>(
    start: usize,
    visited: &mut [bool],
    scope: &FitScope,
    member: impl Fn(usize) -> Option<Participant<'a>>,
) -> Result<Option<UniformGroup>, crate::layout::fit::PlanError> {
    if visited[start] {
        return Ok(None);
    }
    let Some(first) = member(start) else {
        return Ok(None);
    };
    let mut minimum = 0.0_f64;
    let mut maximum = f64::MAX;
    let mut target = f64::MAX;
    let mut indices = Vec::new();
    for (index, seen) in visited.iter_mut().enumerate().skip(start) {
        if *seen {
            continue;
        }
        let Some(item) = member(index).filter(|item| first.same_role(item)) else {
            continue;
        };
        let (lower, upper) = item.fit.bounds(item.style.get_font_size())?;
        minimum = minimum.max(lower);
        maximum = maximum.min(upper);
        target = target.min(item.selected);
        *seen = true;
        if indices.len() == indices.capacity() {
            let additional = indices.len().max(1);
            crate::data::source::reserve_source(&mut indices, additional)?;
        }
        indices.push(index);
    }
    if minimum > maximum {
        return Err(scope
            .failure(
                crate::layout::fit::FitKind::Text,
                "uniform text group has no common permitted font size",
            )
            .into());
    }
    Ok(Some(UniformGroup {
        indices,
        minimum,
        maximum,
        target: target.clamp(minimum, maximum),
    }))
}

/// Called by one actual role before its selected metrics allocate geometry.
/// Independent slots never call this together. Different contrast appearances
/// remain different groups even when their preferred sizes happen to match.
#[expect(
    clippy::too_many_lines,
    reason = "actual group membership, common interval and joint certified trials are frozen together"
)]
pub(crate) fn uniform(
    theme: &crate::text::TextRequestContext<'_, '_>,
    plans: &mut [ResolvedTextPlan],
    scope: &FitScope,
) -> Result<(), crate::layout::fit::PlanError> {
    let mut visited = crate::data::source::collect_source(plans.iter().map(|_| Ok(false)))?;
    for start in 0..plans.len() {
        let Some(UniformGroup {
            indices,
            minimum,
            maximum,
            target,
        }) = uniform_group(start, &mut visited, scope, |index| {
            let plan = &plans[index];
            if !is_uniform(plan) {
                return None;
            }
            let input = plan.fit_input.as_ref().expect("uniform fit input");
            Some(Participant {
                style: &input.appearance,
                contrast: input.contrast_role,
                fit: plan.request.as_ref()?.get_fit()?,
                selected: plan.style.font_size,
            })
        })?
        else {
            continue;
        };
        let mut members = Vec::new();
        crate::data::source::reserve_source(&mut members, indices.len())?;
        for &index in &indices {
            let plan = &plans[index];
            let input = plan.fit_input.as_ref().expect("uniform fit input");
            let request = plan.request.as_ref().expect("uniform request");
            members.push(GroupMember {
                source: match plan.inline_coverage.as_ref().and_then(|c| c.original()) {
                    Some(text) => text.try_copy()?,
                    None => crate::Text::new(crate::data::source::copy_source_string(
                        plan.original_source(),
                    )?),
                },
                input: Arc::clone(input),
                request: request.clone(),
            });
        }
        if indices
            .iter()
            .all(|&index| plans[index].style.font_size.to_bits() == target.to_bits())
        {
            let identity = crate::data::source::source_arc((scope.address.clone(), members))?;
            for &index in &indices {
                plans[index].payload_mut().fit_group = Some(Arc::clone(&identity));
            }
            continue;
        }
        let mut accepted = None;
        for abbreviated in [false, true] {
            if abbreviated
                && !members.iter().any(|member| {
                    member
                        .request
                        .instructions()
                        .overflow
                        .as_ref()
                        .is_some_and(|overflow| overflow.ellipsis.is_some())
                })
            {
                continue;
            }
            let mut initial = Some(target);
            let mut size = target;
            loop {
                let trace = Arc::new(stability::Stability::new(size, minimum));
                let trial_appearance = theme.theme.clone();
                let mut trial = crate::text::TextRequestContext {
                    theme: &trial_appearance,
                    ..*theme
                };
                trial.trial.size_trace = Some(&trace);
                let mut selected = Vec::new();
                crate::data::source::reserve_source(&mut selected, indices.len())?;
                let mut miss = false;
                for (&index, member) in indices.iter().zip(&members) {
                    let mut request = member.request.clone();
                    trial.trial.height = member.input.height;
                    trial.trial.tick = member.input.tick;
                    trial.trial.padding = member.input.padding.as_ref();
                    request.edit_instructions().fit = None;
                    if abbreviated
                        || (member.request.instructions().fit_priority
                            == Some(TextFitPriority::PreferredSizeFirst)
                            && size.to_bits()
                                == member
                                    .input
                                    .appearance
                                    .get_font_size()
                                    .clamp(minimum, maximum)
                                    .to_bits())
                    {
                        if let Some(overflow) = request.edit_instructions().overflow.as_mut() {
                            overflow.failure = TextFailure::Error;
                        }
                    } else {
                        request = complete_request(&request);
                    }
                    let style = member.input.appearance.clone().font_size(size)?;
                    // Bind each member's original paragraph before scaling. A
                    // projection cannot reconstruct formula boxes or run styles.
                    let authored =
                        trial.authored(&member.source, (&member.input.appearance).into())?;
                    let (context, display) = authored.bind(&trial);
                    match super::request::measure_unfitted(
                        &context,
                        display,
                        TextAppearance {
                            theme: &style,
                            exact_override: member.input.exact_override,
                            layout: Some(&request),
                        },
                        member.input.width,
                        plans[index].style.alignment,
                        &plans[index].style.provenance.owner,
                        scope,
                    )? {
                        FitOutcome::Measured(mut plan) => {
                            plan.1 = None;
                            plan.payload_mut().fit_input = Some(Arc::clone(&member.input));
                            selected.push(plan.with_request(Some(&member.request)));
                        }
                        FitOutcome::Miss(_) => miss = true,
                    }
                }
                if !miss {
                    accepted = Some(selected);
                    break;
                }
                if initial.take().is_some() {
                    size = maximum;
                    continue;
                }
                let lower = trace.lower().map_err(metric_error)?;
                if lower <= minimum {
                    break;
                }
                size = f64::from_bits(lower.to_bits() - 1);
            }
            if accepted.is_some() {
                break;
            }
        }
        let selected = if let Some(selected) = accepted {
            selected
        } else {
            crate::layout::fit::collect(
                "uniform text floor",
                indices.iter().zip(&members).map(|(&index, member)| {
                    let request = member
                        .request
                        .clone()
                        .fit(crate::text::TextFit::range(minimum, minimum)?);
                    let authored =
                        theme.authored(&member.source, (&member.input.appearance).into())?;
                    let (context, display) = authored.bind(theme);
                    let result = super::request::measure_quanta(
                        &context,
                        display,
                        TextAppearance {
                            theme: &member.input.appearance,
                            exact_override: member.input.exact_override,
                            layout: Some(&request),
                        },
                        member.input.width,
                        plans[index].style.alignment,
                        &plans[index].style.provenance.owner,
                        scope,
                    )?;
                    crate::layout::fit::measured(Ok(result))
                        .map(|plan| plan.with_request(Some(&member.request)))
                }),
            )?
        };
        let identity = crate::data::source::source_arc((scope.address.clone(), members))?;
        for (&index, mut plan) in indices.iter().zip(selected) {
            plan.payload_mut().fit_group = Some(Arc::clone(&identity));
            plans[index] = plan.freeze_orientation()?;
        }
    }
    Ok(())
}

fn is_uniform(plan: &ResolvedTextPlan) -> bool {
    plan.fit_group.is_none()
        && plan.fit_input.is_some()
        && plan
            .request
            .as_ref()
            .and_then(|request| request.instructions().fit)
            .is_some_and(|fit| fit.grouping == crate::text::TextFitGrouping::Uniform)
}

pub(crate) fn uniform_options(
    theme: &crate::text::TextRequestContext<'_, '_>,
    plans: &mut [Option<ResolvedTextPlan>],
    scope: &FitScope,
) -> Result<(), crate::layout::fit::PlanError> {
    let mut selected =
        crate::data::source::collect_source(plans.iter().flatten().cloned().map(Ok))?;
    uniform(theme, &mut selected, scope)?;
    for (target, plan) in plans.iter_mut().filter(|plan| plan.is_some()).zip(selected) {
        *target = Some(plan);
    }
    Ok(())
}

pub(crate) fn uniform_placed(
    theme: &crate::text::TextRequestContext<'_, '_>,
    text: &mut [crate::render::backend::PlacedText],
    scope: &FitScope,
) -> Result<(), crate::layout::fit::PlanError> {
    if !text.iter().any(|text| is_uniform(&text.plan)) {
        return Ok(());
    }
    let mut plans =
        crate::data::source::collect_source(text.iter().map(|text| Ok(text.plan.clone())))?;
    uniform(theme, &mut plans, scope)?;
    for (text, plan) in text.iter_mut().zip(plans) {
        text.placement = super::placement::remeasure(text.placement, &text.plan, &plan)?;
        text.plan = plan;
    }
    Ok(())
}

pub(crate) fn minimum_height(
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &str,
    appearance: TextAppearance<'_>,
) -> Result<Option<i64>, Error> {
    let Some(request) = appearance
        .layout
        .filter(|request| request.instructions().fit.is_some())
    else {
        return Ok(None);
    };
    if appearance.hidden()
        || request.instructions().orientation.is_some()
        || request
            .instructions()
            .overflow
            .as_ref()
            .is_some_and(|overflow| overflow.failure != TextFailure::Error)
    {
        return Ok(Some(0));
    }
    let minimum = request
        .instructions()
        .fit
        .expect("fit policy")
        .bounds(appearance.theme.get_font_size())?
        .0;
    let environment = theme.text.prepared_font_environment()?;
    if request
        .instructions()
        .overflow
        .as_ref()
        .is_some_and(|overflow| overflow.ellipsis.is_some())
    {
        return Ok(Some(0));
    }
    let metric = nominal_height_evidence(environment, source, appearance).map_err(metric_error)?;
    let count = super::mandatory_paragraph_seeds(source)
        .map_err(metric_error)?
        .len();
    let count = i128::try_from(count)
        .map_err(|_| Error::Render("text minimum paragraph count overflow".into()))?;
    let edges = super::frame::Edges::at(theme.theme, request, minimum)?.vertical()?;
    Ok(Some(super::frame::add(
        metric
            .multiply(&ExactRational::design(1, minimum, 1024).map_err(metric_error)?)
            .map_err(metric_error)?
            .multiply(&ExactRational::new(count, 1).map_err(metric_error)?)
            .map_err(metric_error)?
            .ceil_i64("minimum text height")
            .map_err(metric_error)?,
        edges,
    )?))
}

pub(crate) fn assign_height(
    theme: &crate::text::TextRequestContext<'_, '_>,
    plan: &ResolvedTextPlan,
    height: f64,
    scope: &FitScope,
) -> Result<ResolvedTextPlan, crate::layout::fit::PlanError> {
    let Some(input) = &plan.fit_input else {
        return Ok(plan.clone());
    };
    let appearance = TextAppearance {
        theme: &input.appearance,
        exact_override: input.exact_override,
        layout: plan.request.as_ref(),
    };
    let authored = match plan.inline_coverage.as_ref().and_then(|c| c.original()) {
        Some(text) => theme.authored(text, appearance)?,
        None => crate::theme::AuthoredSource::Literal(plan.original_source()),
    };
    let (mut assigned, display) = authored.bind(theme);
    assigned.trial.padding = input.padding.as_ref();
    crate::layout::fit::measured(super::request::measure_height(
        &assigned,
        display,
        appearance,
        pixels(input.width),
        height,
        plan.style.alignment,
        &plan.style.provenance.owner,
        scope,
    ))
}

pub(crate) fn hard_height(
    theme: &crate::text::TextRequestContext<'_, '_>,
    plan: &ResolvedTextPlan,
) -> Result<(f64, f64), Error> {
    let Some(input) = &plan.fit_input else {
        return Ok((plan.occupied_size().1, plan.style.font_size));
    };
    let request = plan.request.as_ref().expect("fitted request");
    let size = request
        .instructions()
        .fit
        .expect("fitted policy")
        .bounds(input.appearance.get_font_size())?
        .0;
    // A single nominal face cannot bound a formula or fixed-size runs.
    // As for TextPanel, measure the actual paragraph at the permitted floor.
    if let Some(text) = plan.inline_coverage.as_ref().and_then(|c| c.original()) {
        if request
            .get_overflow()
            .is_some_and(|o| *o != TextOverflow::complete())
        {
            return Ok((0.0, size));
        }
        let authored = theme.authored(text, (&input.appearance).into())?;
        let (mut trial, display) = authored.bind(theme);
        trial.trial.padding = input.padding.as_ref();
        let style = input.appearance.clone().font_size(size)?;
        let mut floor = request.clone();
        floor.edit_instructions().fit = None;
        let height = match super::request::measure_quanta(
            &trial,
            display,
            TextAppearance {
                theme: &style,
                exact_override: input.exact_override,
                layout: Some(&floor),
            },
            input.width,
            plan.style.alignment,
            &plan.style.provenance.owner,
            &crate::layout::fit::ROOT_SCOPE,
        )? {
            FitOutcome::Measured(plan) => plan.occupied_size().1,
            FitOutcome::Miss(_) => 0.0,
        };
        return Ok((height, size));
    }
    let height = minimum_height(
        theme,
        plan.original_source(),
        TextAppearance {
            theme: &input.appearance,
            exact_override: input.exact_override,
            layout: Some(request),
        },
    )?
    .unwrap_or(plan.occupied_height_quanta());
    Ok((pixels(height), size))
}

fn line_limit(request: &crate::text::TextLayout) -> Option<usize> {
    let block = request
        .get_bounds()
        .and_then(|bounds| bounds.get_max_lines());
    let marked = request
        .get_overflow()
        .and_then(TextOverflow::get_ellipsis)
        .and_then(crate::text::TextEllipsis::get_max_lines);
    block.into_iter().chain(marked).min()
}

pub(super) fn complete_request(request: &crate::text::TextLayout) -> crate::text::TextLayout {
    let mut complete = request.clone().overflow(TextOverflow::complete());
    if let Some(lines) = line_limit(request) {
        let bounds = complete
            .instructions()
            .bounds
            .unwrap_or(crate::text::TextBounds {
                width: None,
                height: None,
                lines: None,
            });
        complete.edit_instructions().bounds = Some(crate::text::TextBounds {
            lines: Some(lines),
            ..bounds
        });
    }
    complete
}
