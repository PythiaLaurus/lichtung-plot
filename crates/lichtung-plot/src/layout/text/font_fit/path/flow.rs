//! Advance a single analyzed paragraph only when the next real carrier
//! assignment is available. No trial owns a substring or a new bidi paragraph.

use super::{
    bound_capacity, FitScope, Paragraph, Shared, TextAppearance, TextFit, TextLayout,
    TextRequestContext,
};
use crate::layout::text::{
    retain_line, BuiltLine, ResolvedTextPlan, TextLineHeight, TextPlanInput,
};
use crate::{Error, Result};

pub(crate) struct Flow {
    whole: ResolvedTextPlan,
    start: usize,
    lines: Vec<BuiltLine>,
}

impl Flow {
    pub(crate) fn new(
        request: &TextRequestContext<'_, '_>,
        text: &crate::Text,
        appearance: TextAppearance<'_>,
        scope: &FitScope,
        shared: Option<&mut Shared>,
    ) -> Result<Self> {
        // Retain the original analysis only. A new member always starts at
        // byte zero and selects its own lines on its actual parallels.
        let whole = match shared {
            Some(shared) => match &mut shared.preferred {
                Some(plan) => plan.clone(),
                slot @ None => slot
                    .insert(Self::analyze(request, text, appearance, scope)?)
                    .clone(),
            },
            None => Self::analyze(request, text, appearance, scope)?,
        };
        Ok(Self {
            whole,
            start: 0,
            lines: Vec::new(),
        })
    }

    fn analyze(
        request: &TextRequestContext<'_, '_>,
        text: &crate::Text,
        appearance: TextAppearance<'_>,
        scope: &FitScope,
    ) -> Result<ResolvedTextPlan> {
        let layout = appearance.layout.unwrap_or(&TextLayout::EMPTY);
        if layout.get_fit().is_some_and(|fit| fit != TextFit::fixed())
            || layout
                .get_bounds()
                .and_then(|b| b.get_max_lines())
                .is_some()
            || layout.get_fit_priority().is_some()
            || layout.get_overflow().is_some_and(|o| {
                o.get_failure() != crate::text::TextFailure::Error || o.get_ellipsis().is_some()
            })
        {
            return Err(Error::Data("pathtext continue_parts requires fixed size and complete text with Error overflow, without a line cap or fit priority".into()));
        }
        let authored = request.authored(text, appearance)?;
        let (bound, display) = authored.bind(request);
        let paragraph = Paragraph {
            bound,
            display,
            appearance,
            scope,
        };
        let whole = paragraph.shape(
            &paragraph.bound,
            paragraph.display,
            layout.get_direction().unwrap_or_default(),
            appearance.theme.get_font_size(),
            None,
        )?;
        if whole.lines.len() != 1 {
            return Err(Error::Data(
                "pathtext continue_parts requires one paragraph without mandatory breaks".into(),
            ));
        }
        Ok(whole)
    }

    /// Return true once all source has been assigned.
    pub(crate) fn take(&mut self, available: f64) -> Result<bool> {
        let capacity = bound_capacity(available, i64::MAX)?;
        let advance = self.whole.lines[0].logical_advance_quanta;
        if self.start == 0 && advance <= capacity {
            return Ok(true);
        }
        let analysis = self.whole.1.as_ref().expect("retained paragraph analysis");
        let (next, line) =
            analysis.paragraphs[0].select(analysis, self.start, capacity, advance, |trial| {
                Ok(trial.plan.logical_advance_quanta)
            })?;
        retain_line(&mut self.lines, line)?;
        if let Some(start) = next {
            self.start = start;
        }
        Ok(next.is_none())
    }

    pub(crate) fn finish(self) -> Result<ResolvedTextPlan> {
        let plan = self.whole;
        if self.lines.is_empty() {
            return Ok(plan.without_analysis());
        }
        let analysis = plan.1.as_ref().expect("retained paragraph analysis");
        let style = &plan.style;
        let input = TextPlanInput {
            size_trace: None,
            direction: analysis.direction,
            source: &plan.source,
            stack: &style.stack,
            weight: style.weight,
            font_size: style.font_size,
            line_height: TextLineHeight::ResolvedQuanta(style.line_height_quanta),
            maximum_width_quanta: i64::MAX,
            alignment: style.alignment,
            paint: style.paint,
            provenance: style.provenance.clone(),
            exact_override: style.exact_override,
        };
        Ok(analysis
            .finalize_reflow(input, style.line_height_quanta, self.lines)?
            .with_request(plan.request.as_ref()))
    }
}
