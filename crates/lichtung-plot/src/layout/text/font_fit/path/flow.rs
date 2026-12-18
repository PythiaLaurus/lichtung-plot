//! Advance a single analyzed paragraph only when the next real carrier
//! assignment is available. Every trial reflows a whole paragraph or view.

mod uniform;

use super::{
    bound_capacity, policy, scale_design, search, ExactRational, Exhaustion, FitScope, Paragraph,
    Shared, Stability, TextAppearance, TextFit, TextLayout, TextLinePlan, TextRequestContext,
};
use crate::layout::text::{
    prepare_line, proposal_prefixes, resolve_line_height, retain_line, BuiltLine, FontScale,
    LineAssignment, ResolvedTextPlan, TextLineHeight, TextPlanError, TextPlanInput,
};
use crate::text::{TextElision, TextFailure, TextFitGrouping, TextFitPriority};
use crate::{Error, Result};
use std::sync::Arc;

pub(crate) struct Flow {
    basis: ResolvedTextPlan,
    minimum: f64,
    maximum: f64,
    line_height: f64,
    failure: TextFailure,
    role: Option<crate::theme::TextTheme>,
    parts: Assignments,
    selected: Option<Selected>,
}

// A local view is only a selection. Keep the original admitted paragraph
// and its request for any later common-size trial.
enum Selected {
    Complete(Trial),
    View(ResolvedTextPlan),
    // The common floor can change which parts the terminal pen needs.
    Clip,
}

struct Assignments {
    first: usize,
    capacities: Vec<i64>,
    limit: usize,
    exhausted: bool,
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
    advance: i64,
}

impl Flow {
    pub(crate) fn local(
        request: &TextRequestContext<'_, '_>,
        text: &crate::Text,
        appearance: TextAppearance<'_>,
        scope: &FitScope,
        shared: Option<&mut Shared>,
        first: usize,
        mut more: impl FnMut() -> Result<Option<f64>>,
    ) -> Result<Self> {
        let layout = appearance.layout.unwrap_or(&TextLayout::EMPTY);
        let fit = layout.get_fit().unwrap_or_else(TextFit::fixed);
        let failure = layout
            .get_overflow()
            .map_or(TextFailure::Error, crate::text::TextOverflow::get_failure);
        let uniform = fit.get_grouping() == TextFitGrouping::Uniform;
        if failure == TextFailure::Visible {
            return Err(Error::Data(
                "pathtext continue_parts requires Error, Hide or Clip overflow".into(),
            ));
        }
        let preferred = appearance.theme.get_font_size();
        let (minimum, maximum) = fit.bounds(preferred)?;
        let target = preferred.clamp(minimum, maximum);
        let authored = request.authored(text, appearance)?;
        let (bound, display) = authored.bind(request);
        let paragraph = Paragraph {
            bound,
            display,
            appearance,
            scope,
        };
        let analyze = || {
            paragraph.shape(
                &bound,
                display,
                layout.get_direction().unwrap_or_default(),
                target,
                None,
            )
        };
        let basis = match shared {
            Some(shared) => match &mut shared.preferred {
                Some(plan) => plan.clone(),
                slot @ None => slot.insert(analyze()?).clone(),
            },
            None => analyze()?,
        };
        require_paragraph(&basis)?;
        let limit = super::line_limit(layout).unwrap_or(usize::MAX);
        let mut flow = Self {
            basis,
            minimum,
            maximum,
            line_height: appearance.theme.get_line_height(),
            failure,
            role: uniform.then(|| appearance.theme.try_copy()).transpose()?,
            parts: Assignments {
                first,
                capacities: Vec::new(),
                limit,
                exhausted: false,
            },
            selected: None,
        };
        let mut preferred = Trial::default();
        if let Some(miss) = flow.parts.extend(&flow.basis, &mut preferred, &mut more)? {
            if limit > 0 {
                flow.fit(&paragraph, layout, &mut more)?;
            }
            if flow.selected.is_none() {
                flow.terminal(minimum, || miss)?;
            }
        } else {
            flow.selected = Some(Selected::Complete(preferred));
        }
        Ok(flow)
    }

    fn terminal(&mut self, floor: f64, miss: impl FnOnce() -> Error) -> Result<()> {
        self.minimum = floor;
        self.selected = match self.failure {
            TextFailure::Hide => None,
            TextFailure::Clip if self.parts.limit > 0 => Some(Selected::Clip),
            _ => return Err(miss()),
        };
        Ok(())
    }

    fn fit(
        &mut self,
        paragraph: &Paragraph<'_, '_>,
        layout: &TextLayout,
        more: &mut impl FnMut() -> Result<Option<f64>>,
    ) -> Result<()> {
        let target = self.basis.style.font_size;
        let preferred_first = policy(layout).is_some()
            && layout.get_fit_priority() == Some(TextFitPriority::PreferredSizeFirst);
        if preferred_first {
            let trace = Arc::new(Stability::new(target, target));
            self.selected = self.parts.views(&self.basis, paragraph, &trace, more)?;
            if self.selected.is_some() || self.minimum.to_bits() == self.maximum.to_bits() {
                return Ok(());
            }
        }
        if self.minimum < self.maximum {
            self.selected = search(
                self.minimum,
                self.maximum,
                &[],
                Exhaustion::Cells,
                |trace| {
                    crate::operation::checkpoint()?;
                    self.parts.fit(&self.basis, trace, more)
                },
            )?
            .map(Selected::Complete);
        }
        if self.selected.is_none() && policy(layout).is_some() {
            self.selected = search(
                self.minimum,
                self.maximum,
                &[target],
                Exhaustion::Cells,
                |trace| self.parts.views(&self.basis, paragraph, trace, more),
            )?;
        }
        Ok(())
    }

    pub(crate) fn size(&self) -> f64 {
        match &self.selected {
            None | Some(Selected::Clip) => self.minimum,
            Some(Selected::Complete(trial)) => trial
                .resized
                .as_ref()
                .map_or(self.basis.style.font_size, |r| r.trace.size),
            Some(Selected::View(plan)) => plan.style.font_size,
        }
    }

    pub(crate) fn finish(
        mut self,
        mut more: impl FnMut() -> Result<Option<f64>>,
    ) -> Result<Option<ResolvedTextPlan>> {
        let trial = match self.selected {
            None => return Ok(None),
            Some(Selected::Complete(trial)) => trial,
            Some(Selected::View(plan)) => return Ok(Some(plan)),
            Some(Selected::Clip) => self.parts.clip(&self.basis, self.minimum, &mut more)?,
        };
        trial.finish(&self.basis, self.line_height).map(Some)
    }
}

fn require_paragraph(plan: &ResolvedTextPlan) -> Result<()> {
    if plan.lines.len() != 1 {
        return Err(Error::Data(
            "pathtext continue_parts requires one paragraph without mandatory breaks".into(),
        ));
    }
    Ok(())
}

impl Assignments {
    fn views(
        &mut self,
        original: &ResolvedTextPlan,
        paragraph: &Paragraph<'_, '_>,
        trace: &Arc<Stability>,
        more: &mut impl FnMut() -> Result<Option<f64>>,
    ) -> Result<Option<Selected>> {
        // Only Middle consults rounded source weights. All other views
        // depend on source boundaries and the original base direction.
        let policy = policy(paragraph.appearance.layout.expect("marked layout")).expect("ellipsis");
        let measured;
        let basis = if policy.get_position() == TextElision::Middle {
            measured = paragraph.full(trace.size, Some(trace))?;
            &measured
        } else {
            original
        };
        // Do not certify incidental glyph positions in rejected views.
        // Replay certifies all reached pen comparisons and constructions
        // on one shared trace, including views which change the line count.
        let local = Arc::new(Stability::new(trace.size, trace.size));
        let selected = paragraph.abbreviate(&basis.lines[0], &local, |plan, _| {
            require_paragraph(&plan)?;
            let Some(trial) = self.fit(&plan, trace, more)? else {
                return Ok(None);
            };
            Ok(Some(trial.finish(
                &plan,
                paragraph.appearance.theme.get_line_height(),
            )?))
        })?;
        selected
            .map(|(plan, map)| {
                plan.with_display(paragraph.display, map)
                    .map(Selected::View)
            })
            .transpose()
    }

    fn record(&mut self, available: f64) -> Result<i64> {
        let capacity = bound_capacity(available, i64::MAX)?;
        crate::data::source::reserve_source(&mut self.capacities, 1)?;
        self.capacities.push(capacity);
        self.exhausted = self.capacities.len() == self.limit;
        Ok(capacity)
    }

    fn fit(
        &mut self,
        plan: &ResolvedTextPlan,
        trace: &Arc<Stability>,
        more: &mut impl FnMut() -> Result<Option<f64>>,
    ) -> Result<Option<Trial>> {
        let local = Trial::replay(plan, trace, self)?;
        self.resume(plan, local, more)
    }

    fn resume(
        &mut self,
        plan: &ResolvedTextPlan,
        local: Option<(Trial, bool)>,
        more: &mut impl FnMut() -> Result<Option<f64>>,
    ) -> Result<Option<Trial>> {
        let Some((mut trial, done)) = local else {
            return Ok(None);
        };
        if !done && self.extend(plan, &mut trial, more)?.is_some() {
            return Ok(None);
        }
        Ok(Some(trial))
    }

    // Start again from the admitted original, never a failed view. Only
    // probe the next assignment if the current line really has a suffix.
    fn clip(
        &mut self,
        plan: &ResolvedTextPlan,
        floor: f64,
        more: &mut impl FnMut() -> Result<Option<f64>>,
    ) -> Result<Trial> {
        let mut trial = if floor.to_bits() == plan.style.font_size.to_bits() {
            Trial::default()
        } else {
            let trace = Arc::new(Stability::new(floor, floor));
            let (trial, done) = Trial::begin(plan, &trace, self.capacities[0])?;
            if done {
                return Ok(trial);
            }
            trial
        };
        loop {
            crate::operation::check()?;
            let index = trial.lines.len();
            let capacity = self.capacities[index];
            let last_known = index + 1 == self.capacities.len();
            let assignment = if last_known && self.exhausted {
                LineAssignment::Remainder
            } else {
                LineAssignment::Clip(capacity)
            };
            let (next, line) = trial.pick(plan, assignment)?;
            let Some(start) = next else {
                retain_line(&mut trial.lines, line)?;
                break;
            };
            if last_known {
                let Some(available) = more()? else {
                    self.exhausted = true;
                    let (_, tail) = trial.pick(plan, LineAssignment::Remainder)?;
                    retain_line(&mut trial.lines, tail)?;
                    break;
                };
                self.record(available)?;
            }
            retain_line(&mut trial.lines, line)?;
            trial.start = start;
        }
        Ok(trial)
    }

    // Both the initial trial and any unfinished replay pull geometry here.
    // Preserve the spatial diagnostic separately from fatal guide errors.
    // Even under a zero cap the starting assignment must exist.
    fn extend(
        &mut self,
        plan: &ResolvedTextPlan,
        trial: &mut Trial,
        more: &mut impl FnMut() -> Result<Option<f64>>,
    ) -> Result<Option<Error>> {
        loop {
            let part = self.first + self.capacities.len();
            crate::operation::check()?;
            let Some(available) = more()? else {
                self.exhausted = true;
                return Ok(Some(Error::Render(
                    format!("route exhausted: missing pathtext part {part} for remaining text")
                        .into(),
                )));
            };
            if self.limit == 0 {
                return Ok(Some(Error::Render(
                    "pathtext cannot fit under a zero line cap".into(),
                )));
            }
            let capacity = self.record(available)?;
            if trial.start == 0 && plan.lines[0].logical_advance_quanta <= capacity {
                return Ok(None);
            }
            match trial.select(plan, capacity) {
                Ok(true) => return Ok(None),
                Ok(false) if self.exhausted => {
                    return Ok(Some(Error::Render(
                        format!("pathtext cannot finish within {} lines", self.limit).into(),
                    )))
                }
                Ok(false) => (),
                Err(miss @ TextPlanError::Fit(_)) => {
                    return Ok(Some(Error::from(miss).with_prefix(&format!(
                        "pathtext part {part}, {available} CSS px available"
                    ))))
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

impl Trial {
    fn finish(self, plan: &ResolvedTextPlan, line_height: f64) -> Result<ResolvedTextPlan> {
        if self.lines.is_empty() {
            return Ok(plan.without_analysis());
        }
        let size = self.resized.map_or(plan.style.font_size, |r| r.trace.size);
        let analysis = plan.1.as_ref().expect("retained paragraph analysis");
        let style = &plan.style;
        let line_height = resolve_line_height(TextLineHeight::Multiplier(line_height), size)?;
        let input = TextPlanInput {
            frame: None,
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
        Ok(analysis
            .finalize_reflow(input, line_height, self.lines)?
            .with_request(plan.request.as_ref()))
    }

    fn begin(plan: &ResolvedTextPlan, trace: &Arc<Stability>, first: i64) -> Result<(Self, bool)> {
        let analysis = plan.1.as_ref().expect("retained paragraph analysis");
        let paragraph = &analysis.paragraphs[0];
        let original = &plan.lines[0];
        let styles = paragraph.context.styles.as_ref();
        let constructions = original.objects.iter().any(|o| {
            styles
                .and_then(|s| s.object(o.span.range().start))
                .is_some_and(|o| !o.fixed_advance())
        });
        // A derived view already has a whole pen at this size. Only a
        // size change or a construction needing internal rounding evidence
        // requires us to build that pen again.
        let rebuilt = if !constructions && plan.style.font_size.to_bits() == trace.size.to_bits() {
            None
        } else {
            Some(prepare_line(
                &analysis.environment,
                &plan.source,
                paragraph.span,
                paragraph.span,
                original.ending_grapheme_index,
                FontScale {
                    size: trace.size,
                    factor: None,
                    trace: constructions.then_some(trace),
                },
                paragraph.bidi.as_ref().ok_or_else(|| {
                    Error::Render("pathtext requires a nonempty shaped line".into())
                })?,
                &paragraph.items,
                &paragraph.context,
            )?)
        };
        let whole = rebuilt.as_ref().map_or(original, |line| &line.plan);
        let mut resized = Resized {
            trace: trace.clone(),
            prefixes: Vec::new(),
            constructions,
            advance: whole.logical_advance_quanta,
        };
        let mut trial = Self::default();
        if resized.measure(whole, first)? <= first {
            if let Some(line) = rebuilt {
                retain_line(&mut trial.lines, line)?;
                trial.resized = Some(resized);
            }
            return Ok((trial, true));
        }
        let wrapping = paragraph.wrapping(&plan.source, original, plan.style.font_size)?;
        resized.prefixes = proposal_prefixes(
            whole,
            &wrapping.boundaries,
            FontScale {
                trace: Some(trace),
                ..resized.scale()
            },
        )?;
        trial.resized = Some(resized);
        Ok((trial, false))
    }

    fn replay(
        plan: &ResolvedTextPlan,
        trace: &Arc<Stability>,
        parts: &Assignments,
    ) -> Result<Option<(Self, bool)>> {
        let (mut trial, done) = Self::begin(plan, trace, parts.capacities[0])?;
        if done {
            return Ok(Some((trial, true)));
        }
        for &capacity in &parts.capacities {
            crate::operation::check()?;
            match trial.select(plan, capacity) {
                Ok(true) => return Ok(Some((trial, true))),
                Ok(false) => (),
                Err(TextPlanError::Fit(_)) => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        }
        Ok((!parts.exhausted).then_some((trial, false)))
    }

    fn select(
        &mut self,
        plan: &ResolvedTextPlan,
        capacity: i64,
    ) -> std::result::Result<bool, TextPlanError> {
        let (next, line) = self.pick(plan, LineAssignment::Fit(capacity))?;
        retain_line(&mut self.lines, line)?;
        if let Some(start) = next {
            self.start = start;
        }
        Ok(next.is_none())
    }

    fn pick(
        &self,
        plan: &ResolvedTextPlan,
        assignment: LineAssignment,
    ) -> std::result::Result<(Option<usize>, BuiltLine), TextPlanError> {
        let analysis = plan.1.as_ref().expect("retained paragraph analysis");
        let resized = self.resized.as_ref();
        analysis.paragraphs[0].select(
            analysis,
            self.start,
            assignment,
            resized.map_or(plan.lines[0].logical_advance_quanta, |r| r.advance),
            resized.map(|r| (r.scale(), r.prefixes.as_slice())),
            |l| match (resized, assignment) {
                (Some(r), LineAssignment::Fit(capacity)) => r.measure(&l.plan, capacity),
                _ => Ok(l.plan.logical_advance_quanta),
            },
        )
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
