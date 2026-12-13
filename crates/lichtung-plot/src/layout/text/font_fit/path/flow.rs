//! Advance a single analyzed paragraph only when the next real carrier
//! assignment is available. No trial owns a substring or a new bidi paragraph.

use super::{
    bound_capacity, scale_design, search, ExactRational, Exhaustion, FitScope, Paragraph, Shared,
    Stability, TextAppearance, TextFit, TextLayout, TextLinePlan, TextRequestContext,
};
use crate::layout::text::{
    prepare_line, proposal_prefixes, resolve_line_height, retain_line, BuiltLine, FontScale,
    ResolvedTextPlan, TextLineHeight, TextPlanError, TextPlanInput,
};
use crate::text::{TextFailure, TextFitGrouping};
use crate::{Error, Result};
use std::sync::Arc;

pub(crate) struct Flow {
    basis: ResolvedTextPlan,
    minimum: f64,
    maximum: f64,
    line_height: f64,
    hide: bool,
    capacities: Vec<i64>,
    trial: Option<Trial>,
}

#[derive(Default)]
struct Trial {
    resized: Option<Resized>,
    start: usize,
    lines: Vec<BuiltLine>,
}

struct Resized {
    trace: Arc<Stability>,
    prefixes: Vec<ExactRational>,
    constructions: bool,
}

impl Flow {
    pub(crate) fn new(
        request: &TextRequestContext<'_, '_>,
        text: &crate::Text,
        appearance: TextAppearance<'_>,
        scope: &FitScope,
        shared: Option<&mut Shared>,
    ) -> Result<Self> {
        let layout = appearance.layout.unwrap_or(&TextLayout::EMPTY);
        let fit = layout.get_fit().unwrap_or_else(TextFit::fixed);
        let overflow = layout.get_overflow();
        if fit.get_grouping() != TextFitGrouping::Independent
            || layout
                .get_bounds()
                .and_then(|b| b.get_max_lines())
                .is_some()
            || layout.get_fit_priority().is_some()
            || overflow.is_some_and(|o| {
                !matches!(o.get_failure(), TextFailure::Error | TextFailure::Hide)
                    || o.get_ellipsis().is_some()
            })
        {
            return Err(Error::Data("pathtext continue_parts requires independent fitting and complete text with Error or Hide overflow, without a line cap or fit priority".into()));
        }
        let preferred = appearance.theme.get_font_size();
        let (minimum, maximum) = fit.bounds(preferred)?;
        let target = preferred.clamp(minimum, maximum);
        // Only the original analysis is shared. Every member starts from
        // byte zero, with its own capacity history and selected lines.
        let analyze = || Self::analyze(request, text, appearance, scope, target);
        let basis = match shared {
            Some(shared) => match &mut shared.preferred {
                Some(plan) => plan.clone(),
                slot @ None => slot.insert(analyze()?).clone(),
            },
            None => analyze()?,
        };
        Ok(Self {
            basis,
            minimum,
            maximum,
            line_height: appearance.theme.get_line_height(),
            hide: overflow.is_some_and(|o| o.get_failure() == TextFailure::Hide),
            capacities: Vec::new(),
            trial: Some(Trial::default()),
        })
    }

    fn analyze(
        request: &TextRequestContext<'_, '_>,
        text: &crate::Text,
        appearance: TextAppearance<'_>,
        scope: &FitScope,
        size: f64,
    ) -> Result<ResolvedTextPlan> {
        let authored = request.authored(text, appearance)?;
        let (bound, display) = authored.bind(request);
        let paragraph = Paragraph {
            bound,
            display,
            appearance,
            scope,
        };
        let direction = appearance
            .layout
            .and_then(TextLayout::get_direction)
            .unwrap_or_default();
        let plan = paragraph.shape(&paragraph.bound, paragraph.display, direction, size, None)?;
        if plan.lines.len() != 1 {
            return Err(Error::Data(
                "pathtext continue_parts requires one paragraph without mandatory breaks".into(),
            ));
        }
        Ok(plan)
    }

    /// Stop the geometry visitor on complete text or a terminal Hide.
    pub(crate) fn take(&mut self, available: f64) -> Result<bool> {
        let capacity = bound_capacity(available, i64::MAX)?;
        let trial = self.trial.as_mut().expect("active flow");
        let advance = self.basis.lines[0].logical_advance_quanta;
        if trial.start == 0 && advance <= capacity {
            return Ok(true);
        }
        if self.minimum < self.maximum {
            crate::data::source::reserve_source(&mut self.capacities, 1)?;
            self.capacities.push(capacity);
        }
        match trial.select(&self.basis, capacity, advance) {
            Ok(done) => Ok(done),
            Err(miss @ TextPlanError::Fit(_)) => self.retry(false, miss.into()),
            Err(error) => Err(error.into()),
        }
    }

    // Replay only the capacities, not the carrier. A candidate that still
    // needs another part suspends the search until that real part arrives.
    // At end of route every candidate must consume the entire paragraph.
    fn retry(&mut self, exhausted: bool, miss: Error) -> Result<bool> {
        self.trial = None;
        if self.minimum < self.maximum {
            let selected = search(
                self.minimum,
                self.maximum,
                &[],
                Exhaustion::Cells,
                |trace| {
                    crate::operation::checkpoint()?;
                    Trial::replay(&self.basis, trace, &self.capacities, exhausted)
                },
            )?;
            if let Some((trial, done)) = selected {
                self.trial = Some(trial);
                return Ok(done);
            }
        }
        if self.hide {
            Ok(true)
        } else {
            Err(miss)
        }
    }

    pub(crate) fn finish(mut self, next: Option<usize>) -> Result<Option<ResolvedTextPlan>> {
        if let Some(part) = next {
            self.retry(
                true,
                Error::Render(
                    format!("route exhausted: missing pathtext part {part} for remaining text")
                        .into(),
                ),
            )?;
        }
        let Some(trial) = self.trial else {
            return Ok(None);
        };
        let plan = self.basis;
        if trial.lines.is_empty() {
            return Ok(Some(plan.without_analysis()));
        }
        let size = trial.resized.map_or(plan.style.font_size, |r| r.trace.size);
        let analysis = plan.1.as_ref().expect("retained paragraph analysis");
        let style = &plan.style;
        let line_height = resolve_line_height(TextLineHeight::Multiplier(self.line_height), size)?;
        let input = TextPlanInput {
            size_trace: None,
            direction: analysis.direction,
            source: &plan.source,
            stack: &style.stack,
            weight: style.weight,
            font_size: size,
            line_height: TextLineHeight::ResolvedQuanta(line_height),
            maximum_width_quanta: i64::MAX,
            alignment: style.alignment,
            paint: style.paint,
            provenance: style.provenance.clone(),
            exact_override: style.exact_override,
        };
        Ok(Some(
            analysis
                .finalize_reflow(input, line_height, trial.lines)?
                .with_request(plan.request.as_ref()),
        ))
    }
}

impl Trial {
    fn replay(
        plan: &ResolvedTextPlan,
        trace: &Arc<Stability>,
        capacities: &[i64],
        exhausted: bool,
    ) -> Result<Option<(Self, bool)>> {
        let analysis = plan.1.as_ref().expect("retained paragraph analysis");
        let paragraph = &analysis.paragraphs[0];
        let original = &plan.lines[0];
        let styles = paragraph.context.styles.as_ref();
        let constructions = original.objects.iter().any(|o| {
            styles
                .and_then(|s| s.object(o.span.range().start))
                .is_some_and(|o| !o.fixed_advance())
        });
        let mut resized = Resized {
            trace: trace.clone(),
            prefixes: Vec::new(),
            constructions,
        };
        let whole = prepare_line(
            &analysis.environment,
            &plan.source,
            paragraph.span,
            paragraph.span,
            original.ending_grapheme_index,
            resized.scale(),
            paragraph.bidi.as_ref().expect("nonempty paragraph"),
            &paragraph.items,
            &paragraph.context,
        )?;
        let mut trial = Self::default();
        let first = capacities[0];
        if resized.measure(&whole.plan, first)? <= first {
            retain_line(&mut trial.lines, whole)?;
            trial.resized = Some(resized);
            return Ok(Some((trial, true)));
        }
        let wrapping = paragraph.wrapping(&plan.source, original, plan.style.font_size)?;
        resized.prefixes = proposal_prefixes(
            &whole.plan,
            &wrapping.boundaries,
            FontScale {
                trace: Some(trace),
                ..resized.scale()
            },
        )?;
        trial.resized = Some(resized);
        for &capacity in capacities {
            crate::operation::check()?;
            match trial.select(plan, capacity, whole.plan.logical_advance_quanta) {
                Ok(true) => return Ok(Some((trial, true))),
                Ok(false) => (),
                Err(TextPlanError::Fit(_)) => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        }
        Ok((!exhausted).then_some((trial, false)))
    }

    fn select(
        &mut self,
        plan: &ResolvedTextPlan,
        capacity: i64,
        failed_whole: i64,
    ) -> std::result::Result<bool, TextPlanError> {
        let analysis = plan.1.as_ref().expect("retained paragraph analysis");
        let resized = self.resized.as_ref();
        let (next, line) = analysis.paragraphs[0].select(
            analysis,
            self.start,
            capacity,
            failed_whole,
            resized.map(|r| (r.scale(), r.prefixes.as_slice())),
            |l| match resized {
                Some(r) => r.measure(&l.plan, capacity),
                None => Ok(l.plan.logical_advance_quanta),
            },
        )?;
        retain_line(&mut self.lines, line)?;
        if let Some(start) = next {
            self.start = start;
        }
        Ok(next.is_none())
    }
}

impl Resized {
    fn scale(&self) -> FontScale<'_> {
        FontScale {
            size: self.trace.size,
            trace: self.constructions.then_some(&self.trace),
            factor: None,
        }
    }

    fn measure(
        &self,
        line: &TextLinePlan,
        capacity: i64,
    ) -> std::result::Result<i64, TextPlanError> {
        // Size-dependent constructions already trace their internal
        // roundings and the entire pen. Otherwise each contextual trial
        // has an affine advance; certify only its comparison with Q.
        if self.constructions {
            return Ok(line.logical_advance_quanta);
        }
        let scale = FontScale {
            trace: Some(&self.trace),
            ..self.scale()
        };
        let mut advance = ExactRational::ZERO;
        for run in &line.runs {
            crate::operation::check()?;
            let width = scale_design(run.design_x_advance, run.scale(scale), run.units_per_em)?;
            advance = advance.add(&width, "pathtext trial advance")?;
        }
        for object in &line.objects {
            advance = advance.add(&object.advance, "fixed object advance")?;
        }
        advance.path_advance(capacity)
    }
}
