//! Measured common text, in ordinary role typography and containing geometry.

use crate::layout::fit::{self, FitScope, PlanError};
use crate::layout::text::placement;
use crate::layout::PixelRect;
use crate::render::backend::PlacedText;
use crate::{text::TextAlignment, Error, Text};

#[derive(Debug)]
pub(crate) struct ExplanationPlan {
    pub(crate) text: PlacedText,
    pub(crate) height: f64,
}

impl ExplanationPlan {
    /// Relative to the top-left of the allocated slot, with downward-negative y.
    pub(crate) fn measure<'a>(
        text: &'a Text,
        role: impl Into<crate::text::TextAppearance<'a>>,
        width: f64,
        default: TextAlignment,
        theme: &crate::text::TextRequestContext<'_, '_>,
        scope: &FitScope,
    ) -> Result<Option<Self>, PlanError> {
        let alignment = text.resolved_alignment(default);
        let plan = fit::measured(fit::single_authored(
            theme,
            text,
            text.appearance(role),
            width,
            alignment.into(),
            "numeric explanation",
            scope,
        ))?;
        if plan.lines.is_empty() {
            return Ok(None);
        }
        let plan = placement::reserve_rotation(plan)?;
        let (w, h) = plan.occupied_size();
        let local = PixelRect::new(0., w, -h, 0.);
        let (origin, _) = placement::place_block(&plan, local, alignment, None)?;
        let bounds = placement::footprint(origin, &plan)?;
        let height = crate::layout::kernel::required_length(bounds.height().max(h))?;
        let region = PixelRect::new(0., width, -height, 0.);
        let (mut placement, _) = placement::place_block(&plan, region, alignment, None)?;
        // Align the complete footprint, including any ink outside the line
        // metrics. Explicit references and offsets own their own position.
        if !plan
            .request
            .as_ref()
            .is_some_and(|r| r.instructions().anchor.is_some() || r.instructions().offset.is_some())
        {
            placement.position.x += match alignment {
                TextAlignment::Start => -bounds.x0,
                TextAlignment::Center => (w - bounds.x0 - bounds.x1) / 2.,
                TextAlignment::End => w - bounds.x1,
            };
            placement.position.y = origin.position.y - bounds.y1;
        }
        let plan = placement::contain(plan, placement, region, scope)?;
        Ok((!plan.lines.is_empty()).then_some(Self {
            text: PlacedText { plan, placement },
            height,
        }))
    }

    pub(crate) fn at(mut self, x: f64, top: f64) -> PlacedText {
        self.text.placement.position.x += x;
        self.text.placement.position.y += top;
        self.text.plan = self.text.plan.translate_paint_region(x, top);
        self.text
    }
}

pub(crate) fn preferred_width<'a>(
    text: &'a Text,
    role: impl Into<crate::text::TextAppearance<'a>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<f64, Error> {
    crate::layout::interior::sizing::text_width(theme, text, text.appearance(role))
}
