//! Titles of the numeric scales drawn beside a scientific panel. Their
//! representative numbers own a separate stack, formatter and source.
use super::{
    CoordinateExtrasSnapshot, GuideColumnCursor, CHANNEL_GUIDE_INSET, CHANNEL_GUIDE_WIDTH_PX,
};
use crate::elements::LayerSlot;
use crate::layout::{
    fit, text::placement, AddressRole, PixelRect, PreparedTextRequirement, PreparedTextRole,
};
use crate::orchestrator::registration::PlotRegistration;
use crate::render::backend::{PlacedText, Point2D, TextAnchor};
use crate::text::{TextAlignment, TextAppearance, TextRequestContext};
use crate::theme::{ResolvedTheme, TextTheme};
use crate::{Error, NumericValues, Result, Text};

pub(crate) enum ChannelText<'a> {
    Title(&'a Text, LayerSlot, Kind),
    Literal(&'a str),
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Size,
    Width,
    Color,
}

impl Kind {
    pub(super) fn block(self) -> (f64, f64) {
        match self {
            Self::Size => (86., 16.),
            Self::Width => (74., 16.),
            Self::Color => (116., 14.),
        }
    }
}

fn layer_index(slot: LayerSlot) -> Result<usize> {
    match slot {
        LayerSlot::Primary => Ok(0),
        LayerSlot::Added(index) => index
            .checked_add(1)
            .ok_or_else(|| Error::Render("guide layer index overflow".into())),
    }
}

pub(super) fn numeric_title(
    text: &Text,
    values: &NumericValues,
    unit: Option<&str>,
) -> Result<Text> {
    if text.is_provided() {
        return text.try_copy();
    }
    text.resolve_source(match unit {
        Some(unit) => format!("{} ({unit})", values.name()),
        None => crate::data::source::copy_source_string(values.name())?,
    })
}

// Preserve the small tick-derived face for default literal columns.
// Authored blocks inherit guide-title typography before local overrides.
fn style(theme: &ResolvedTheme, title: &Text) -> Result<TextTheme> {
    if !super::titles::default_literal(Some(title)) {
        return theme.typography.guides.legend_title.try_copy();
    }
    let mut style = theme.typography.axes.tick_label.try_copy()?;
    style.font_size = (style.font_size * 0.9).max(6.);
    Ok(style)
}

fn role<'a>(theme: &'a ResolvedTheme, style: &'a TextTheme) -> TextAppearance<'a> {
    TextAppearance::from(style).layout(
        theme
            .guide_text_appearance(crate::guides::GuideTextRole::Title)
            .layout,
    )
}

pub(crate) fn append_requirements(
    registered: &PlotRegistration<'_>,
    title: &Text,
    slot: LayerSlot,
    kind: Kind,
    requirements: &mut Vec<PreparedTextRequirement>,
    stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
) -> Result<()> {
    let index = u32::try_from(layer_index(slot)?)
        .map_err(|_| Error::Render("guide layer index overflow".into()))?;
    let address = registered
        .scope
        .address
        .child(AddressRole::MarkLayer, index)?
        .child(AddressRole::GuideTitle, kind as u32)?;
    PreparedTextRequirement::push_authored(
        requirements,
        address,
        PreparedTextRole::LegendTitle,
        Some(title),
        role(
            &registered.appearance,
            &style(&registered.appearance, title)?,
        ),
        false,
        stage,
    )
}

/// Natural width selection happens before panel feedback. The ordinary
/// channel band already belongs to the body; only its excess is external.
pub(crate) fn right_overhang(
    registered: &PlotRegistration<'_>,
    request: &TextRequestContext<'_, '_>,
) -> Result<f64> {
    let mut width = CHANNEL_GUIDE_WIDTH_PX;
    for (_, title) in super::channel_blocks(registered) {
        let Some(title) = title else { continue };
        crate::operation::check()?;
        if !super::titles::default_literal(Some(title)) {
            let style = style(request, title)?;
            let appearance = title.appearance(role(request, &style));
            if !appearance.hidden() {
                let (hard, _) =
                    fit::authored_widths(request, title, appearance, "channel guide title")?;
                width = width.max(hard + CHANNEL_GUIDE_INSET);
            }
        }
    }
    Ok(width - CHANNEL_GUIDE_WIDTH_PX)
}

impl GuideColumnCursor {
    pub(super) fn start_block(
        &mut self,
        text: &Text,
        kind: Kind,
        slot: LayerSlot,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
        snap: &mut CoordinateExtrasSnapshot,
    ) -> std::result::Result<f64, fit::PlanError> {
        crate::operation::check()?;
        let (block, nominal) = kind.block();
        let scope = scope
            .child(AddressRole::MarkLayer, layer_index(slot)?)?
            .child(AddressRole::GuideTitle, kind as usize)?;
        let style = style(request, text)?;
        let appearance = text.appearance(role(request, &style));
        if appearance.hidden() {
            return Ok(self.reserve(block - nominal));
        }
        let literal = super::titles::default_literal(Some(text)) && appearance.layout.is_none();
        let owner = "channel guide title";
        let width = if literal {
            240.
        } else {
            let (hard, _) = fit::authored_widths(request, text, appearance, owner)?;
            hard.max(CHANNEL_GUIDE_WIDTH_PX - CHANNEL_GUIDE_INSET)
                .min(self.root_width)
        };
        let plan = fit::measured(fit::single_authored(
            request,
            text,
            appearance,
            width,
            TextAlignment::Start.into(),
            owner,
            &scope,
        ))?;
        if plan.lines.is_empty() {
            return Ok(self.reserve(block - nominal));
        }
        if literal && plan.lines.len() == 1 {
            let x = self.reserve(block);
            snap.texts.push(PlacedText::middle(
                plan,
                Point2D::new(x, self.cursor_y),
                TextAnchor::Start,
                0.,
            )?);
            self.cursor_y -= nominal;
            return Ok(x);
        }
        let plan = placement::reserve_rotation(plan)?;
        let (w, h) = plan.occupied_size();
        let gap = request
            .legend
            .lengths(style.get_font_size(), plan.style.font_size)?
            .title_gap
            .pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)?;
        let region = PixelRect::new(0., w, -h, 0.);
        let (placement, _) = placement::place_block(&plan, region, TextAlignment::Start, None)?;
        let bounds = placement::footprint(placement, &plan)?;
        let height = h.max(-bounds.y0) + gap;
        let x = self.reserve(block - nominal + height);
        self.col_width = self.col_width.max(w.max(bounds.x1) + CHANNEL_GUIDE_INSET);
        crate::data::source::reserve_source(&mut self.titles, 1)?;
        self.titles.push(snap.texts.len());
        snap.texts
            .push(PlacedText { plan, placement }.shifted(x, self.cursor_y));
        self.cursor_y -= height;
        Ok(x)
    }
}
