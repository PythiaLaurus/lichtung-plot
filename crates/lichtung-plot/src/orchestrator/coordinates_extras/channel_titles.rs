//! Titles of the channel scales drawn beside a scientific panel. Their
//! representative numbers own a separate stack, formatter and source.
use super::{
    channel_column_width, CoordinateExtrasSnapshot, GuideColumnCursor, CHANNEL_GUIDE_INSET,
};
use crate::elements::LayerSlot;
use crate::layout::{
    fit, text::placement, AddressRole, PixelRect, PreparedTextRequirement, PreparedTextRole,
};
use crate::numeric::{set::FormattedSet, slot::ExplanationPlan};
use crate::orchestrator::registration::PlotRegistration;
use crate::render::backend::PlacedText;
use crate::text::target::{GuideText, LayoutTextSlot, ScaleGuide};
use crate::text::{TextAlignment, TextAppearance, TextRequestContext};
use crate::theme::{ResolvedTheme, TextTheme};
use crate::{Error, NumericValues, Result, Text};

pub(crate) enum ChannelText<'a> {
    Title(&'a Text, LayerSlot, Kind, Option<usize>),
    Literal(&'a str),
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Size,
    Width,
    Color,
}

impl Kind {
    pub(super) fn estimated_height(self) -> f64 {
        match self {
            Self::Size => 86.,
            Self::Width => 74.,
            Self::Color => 116.,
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

pub(super) fn numeric_title(text: &Text, values: &NumericValues) -> Result<Text> {
    if text.is_provided() {
        return text.try_copy();
    }
    let generated = match values.get_unit() {
        Some(unit) => unit.display_title(values.name())?,
        None => Text::new(crate::data::source::copy_source_string(values.name())?),
    };
    text.resolve_generated(generated)
}

pub(super) fn point_size_title(
    text: &Text,
    labels: &crate::formatting::Labels,
    values: &NumericValues,
) -> Result<Text> {
    if text.is_provided() {
        return text.try_copy();
    }
    let raw = values.raw_name();
    let display = if raw.is_empty() {
        String::new()
    } else {
        labels.resolve(raw)?
    };
    let generated = match values.get_unit() {
        Some(unit) => unit.display_title(&display)?,
        None => Text::new(display),
    };
    text.resolve_generated(generated)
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
    component: Option<usize>,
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
    let address = match component {
        Some(component) => address.child(
            AddressRole::GuideTitle,
            u32::try_from(component)
                .map_err(|_| Error::Render("guide component index overflow".into()))?,
        )?,
        None => address,
    };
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
    let initial = channel_column_width(&registered.appearance);
    let mut width = initial;
    for (_, title) in super::channel_blocks(registered) {
        let Some(title) = title else { continue };
        crate::operation::check()?;
        let style = style(request, title)?;
        let appearance = title.appearance(role(request, &style));
        if !appearance.hidden() {
            let (hard, _) =
                fit::authored_widths(request, title, appearance, "channel guide title")?;
            width = width.max(hard + CHANNEL_GUIDE_INSET);
        }
    }
    Ok(width - initial)
}

/// A complete guide set contributes its own common block below the
/// representatives. Both fit and column wrapping use the same measured plan.
pub(super) struct Numbers {
    pub guide: ScaleGuide,
    hidden_explanation: Option<f64>,
    pub set: FormattedSet,
    explanation: Option<ExplanationPlan>,
    pub height: f64,
}

/// A numeric key and its actual representative labels share a single
/// reservation. Formatters run once, before measuring the column.
#[derive(Clone, Copy)]
pub(super) enum Key<'a> {
    Size(&'a crate::scales::SizeScale, (f64, f64), &'a [f64]),
    Width(&'a crate::scales::WidthScale, (f64, f64), &'a [f64]),
    Color(&'a [f64]),
}

pub(super) struct KeyPlan {
    pub labels: Vec<(f64, Option<PlacedText>)>,
    pub height: f64,
    pub inset: f64,
    pub span: f64,
    pub em: f64,
    pub label_x: f64,
    width: f64,
}

/// Width of the keys and labels before any title participates in layout.
pub(super) fn row_width(rows: &[(f64, Option<PlacedText>)], label_x: f64) -> Result<f64> {
    let mut width = label_x;
    for (_, label) in rows {
        if let Some(text) = label {
            let bounds = placement::footprint(text.placement, &text.plan)?;
            width = width.max(label_x + bounds.x1);
        }
    }
    Ok(width)
}

pub(super) fn heading_offsets(title: &PlacedText, body: f64) -> (f64, f64) {
    let width = title.plan.occupied_size().0;
    let spare = (body - width).abs();
    let shift = match title.plan.style.alignment {
        crate::layout::PhysicalTextAlignment::Start => 0.,
        crate::layout::PhysicalTextAlignment::Center => spare / 2.,
        crate::layout::PhysicalTextAlignment::End => spare,
    };
    if width > body {
        (0., shift)
    } else {
        (shift, 0.)
    }
}

/// Categorical and component headings use the tick-derived face for default
/// literals and the complete guide-title role for authored blocks.
/// Measure once with the title role, then align the same plan over the key.
pub(super) fn generated_title(
    text: &Text,
    factor: f64,
    guide: ScaleGuide,
    request: &TextRequestContext<'_, '_>,
    scope: &fit::FitScope,
    snap: &mut CoordinateExtrasSnapshot,
) -> std::result::Result<Option<PlacedText>, fit::PlanError> {
    let style = if super::titles::default_literal(Some(text)) {
        super::label_style(request, factor)?
    } else {
        style(request, text)?
    };
    let appearance = text.appearance(role(request, &style));
    if appearance.hidden() {
        snap.hide_text(guide.title(), appearance.theme.get_font_size())?;
        return Ok(None);
    }
    let plan = fit::measured(fit::single_authored(
        request,
        text,
        appearance,
        240.,
        text.resolved_alignment(TextAlignment::Center).into(),
        "channel guide title",
        scope,
    ))?;
    if plan.lines.is_empty() {
        snap.hide_text(guide.title(), plan.style.font_size)?;
        return Ok(None);
    }
    let plan = placement::reserve_rotation(plan)?;
    let (w, h) = plan.occupied_size();
    let region = PixelRect::new(0., w, -h / 2., h / 2.);
    let (placement, _) = placement::place_block(&plan, region, TextAlignment::Center, None)?;
    Ok(Some(PlacedText { plan, placement }))
}

pub(super) fn label_height(label: Option<&PlacedText>) -> Result<f64> {
    let Some(label) = label else { return Ok(0.) };
    let b = placement::footprint(label.placement, &label.plan)?;
    Ok(2. * b.y1.max(-b.y0))
}

impl Key<'_> {
    fn kind(&self) -> Kind {
        match self {
            Self::Size(..) => Kind::Size,
            Self::Width(..) => Kind::Width,
            Self::Color(_) => Kind::Color,
        }
    }

    fn plan(
        &self,
        numbers: &Numbers,
        scale: f64,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
    ) -> std::result::Result<KeyPlan, fit::PlanError> {
        use super::{Point2D, TextAnchor};
        let em = super::label_style(request, scale)?.get_font_size();
        let gap = 0.3 * em;
        let mut labels = Vec::new();
        crate::data::source::reserve_source(&mut labels, numbers.set.labels.len())?;
        let mut offset = 0.0;
        let mut max_height = 0.0_f64;
        for (i, label) in numbers.set.labels.iter().enumerate() {
            let placed = super::plan_label(
                request,
                request.theme,
                scope,
                label,
                scale,
                Point2D::new(0., 0.),
                TextAnchor::Start,
                0.,
            )?;
            let height = label_height(placed.as_ref())?;
            let symbol = match self {
                Self::Size(s, domain, values) => 2. * s.map(values[i], *domain).round().max(1.),
                Self::Width(s, domain, values) => s.map(values[i], *domain),
                Self::Color(_) => 0.,
            };
            let step = symbol.max(height) + gap;
            labels.push((offset + step / 2., placed));
            offset += step;
            max_height = max_height.max(height);
        }
        let mut inset = 0.;
        let mut span: f64 = 0.;
        if let Self::Color(fracs) = self {
            // Keep every authored boundary at its mapped fraction. Increase
            // the ramp length for tightly spaced labels and large type.
            span = (em * 6.5).max(2. * max_height);
            for pair in fracs.windows(2) {
                let delta = pair[1] - pair[0];
                if delta <= 0. {
                    return Err(scope
                        .failure(
                            fit::FitKind::LegendOrGuide,
                            "colorbar labels have coincident positions",
                        )
                        .into());
                }
                span = span.max((max_height + gap) / delta);
            }
            inset = (0.5 * max_height).max(7.);
            for ((dy, _), fraction) in labels.iter_mut().zip(*fracs) {
                *dy = inset + (1. - fraction) * span;
            }
            offset = 2. * inset + span;
        }
        let label_x = match self {
            Self::Size(scale, ..) => 2. * scale.radius_range().1.max(4.) + 0.45 * em,
            Self::Width(..) => 2.45 * em,
            Self::Color(..) => {
                let bar = crate::decorations::legend::ColorbarStyle::new(request, em)?;
                bar.thickness + bar.outward + 0.4 * em
            }
        };
        Ok(KeyPlan {
            label_x,
            width: row_width(&labels, label_x)?,
            labels,
            height: offset + 0.8 * em,
            inset,
            span,
            em,
        })
    }
}

struct Heading {
    text: PlacedText,
    height: f64,
}

impl GuideColumnCursor {
    pub(super) fn measure_numbers(
        &self,
        guide: ScaleGuide,
        set: FormattedSet,
        scale: f64,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
    ) -> std::result::Result<Numbers, fit::PlanError> {
        let mut explanation = None;
        let mut height = 0.;
        if let Some(text) = super::titles::visible(set.explanation.as_ref()) {
            let style = super::label_style(request, scale)?;
            set.admit_explanation(request, &style)?;
            let (hard, _) = fit::authored_widths(
                request,
                text,
                text.appearance(&style),
                "channel guide explanation",
            )?;
            let width = hard
                .max(self.initial_width - CHANNEL_GUIDE_INSET)
                .min(self.root_width);
            explanation = ExplanationPlan::measure(
                text,
                &style,
                width,
                TextAlignment::Start,
                request,
                scope,
            )?;
            if let Some(plan) = &explanation {
                height = request
                    .legend
                    .lengths(style.get_font_size(), plan.text.plan.style.font_size)?
                    .row_gap
                    .add_pixels(plan.height)?
                    .pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil)?;
            }
        }
        let hidden_explanation = if explanation.is_none() {
            set.explanation
                .as_ref()
                .map(|text| {
                    let style = super::label_style(request, scale)?;
                    Ok::<_, Error>(text.appearance(&style).theme.get_font_size())
                })
                .transpose()?
        } else {
            None
        };
        Ok(Numbers {
            guide,
            hidden_explanation,
            set,
            explanation,
            height,
        })
    }

    pub(super) fn finish_numbers(
        &mut self,
        numbers: Numbers,
        snap: &mut CoordinateExtrasSnapshot,
    ) -> Result<()> {
        if numbers.set.context.is_some() {
            snap.retain_set(crate::data::source::source_arc(numbers.set)?)?;
        }
        let slot = LayoutTextSlot::Scale(numbers.guide, GuideText::Explanation);
        if let Some(plan) = numbers.explanation {
            let top = self.cursor_y;
            self.cursor_y -= numbers.height;
            snap.push_guide_text(slot, plan.at(self.origin_x, top))?;
        } else if let Some(size) = numbers.hidden_explanation {
            snap.hide_text(slot, size)?;
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the title and reached numeric set share a column reservation, after title validation"
    )]
    pub(super) fn start_block(
        &mut self,
        text: &Text,
        key: Key<'_>,
        guide: ScaleGuide,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
        snap: &mut CoordinateExtrasSnapshot,
        numbers: impl FnOnce() -> Result<FormattedSet>,
    ) -> std::result::Result<(f64, Numbers, KeyPlan), fit::PlanError> {
        let kind = key.kind();
        let heading = self.measure_title(text, kind, guide.layer, request, scope)?;
        let scale = match kind {
            Kind::Color => 0.8,
            Kind::Size | Kind::Width => 0.82,
        };
        let numbers = self.measure_numbers(guide, numbers()?, scale, request, scope)?;
        let plan = key.plan(&numbers, scale, request, scope)?;
        let height = heading.as_ref().map_or(0., |h| h.height);
        let mut x = self.reserve(plan.height + height + numbers.height, snap, scope)?;
        if let Some(heading) = heading {
            let (title_dx, body_dx) = heading_offsets(&heading.text, plan.width);
            let title = heading.text.shifted(x + title_dx, self.cursor_y);
            x += body_dx;
            snap.push_guide_text(guide.title(), title)?;
            self.cursor_y -= height;
        } else {
            let style = style(request, text)?;
            snap.hide_text(
                guide.title(),
                text.appearance(role(request, &style)).theme.get_font_size(),
            )?;
        }
        self.col_width = self
            .col_width
            .max(x - self.origin_x + plan.width + CHANNEL_GUIDE_INSET);
        Ok((x, numbers, plan))
    }

    fn measure_title(
        &self,
        text: &Text,
        kind: Kind,
        slot: LayerSlot,
        request: &TextRequestContext<'_, '_>,
        scope: &fit::FitScope,
    ) -> std::result::Result<Option<Heading>, fit::PlanError> {
        crate::operation::check()?;
        let scope = scope
            .child(AddressRole::MarkLayer, layer_index(slot)?)?
            .child(AddressRole::GuideTitle, kind as usize)?;
        let style = style(request, text)?;
        let appearance = text.appearance(role(request, &style));
        if appearance.hidden() {
            return Ok(None);
        }
        let owner = "channel guide title";
        let (hard, _) = fit::authored_widths(request, text, appearance, owner)?;
        let width = hard
            .max(self.initial_width - CHANNEL_GUIDE_INSET)
            .min(self.root_width);
        let plan = fit::measured(fit::single_authored(
            request,
            text,
            appearance,
            width,
            text.resolved_alignment(TextAlignment::Center).into(),
            owner,
            &scope,
        ))?;
        if plan.lines.is_empty() {
            return Ok(None);
        }
        let plan = placement::reserve_rotation(plan)?;
        let (w, h) = plan.occupied_size();
        let gap = request
            .legend
            .lengths(style.get_font_size(), plan.style.font_size)?
            .title_gap
            .pixels_rounded(crate::layout::kernel::SpatialRounding::NearestEven)?;
        let region = PixelRect::new(0., w, -h, 0.);
        let (placement, _) = placement::place_block(&plan, region, TextAlignment::Center, None)?;
        let bounds = placement::footprint(placement, &plan)?;
        let height = h.max(-bounds.y0) + gap;
        Ok(Some(Heading {
            text: PlacedText { plan, placement },
            height,
        }))
    }
}
