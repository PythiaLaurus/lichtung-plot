//! Discrete literal samples. Labels are optional text occurrences, never keys or ticks.

use super::{add, hard, length, pixels};
use crate::decorations::legend::{GuideText, GuideTextRole, LegendCall, LegendMetrics};
use crate::guides::Swatches;
use crate::layout::fit::{self, FitKind, FitScope, PlanError};
use crate::layout::kernel::{ceil_spatial_quanta, FeedbackRound};
use crate::layout::{text::placement, AddressRole, PixelRect};
use crate::render::backend::{FillStyle, PlacedText, Point2D};
use crate::text::{TextAlignment, TextRequestContext};
use crate::theme::spacing::ExactLength;
use crate::{Color, Error, Result};
use std::sync::Arc;

fn thickness(strip: &Swatches, metrics: &LegendMetrics) -> Result<i64> {
    strip
        .cell_size
        .map_or_else(|| hard(&metrics.exact.key_width), |side| Ok(side.quanta()))
}

pub(super) fn minimum_height(
    strip: &Swatches,
    horizontal: bool,
    metrics: &LegendMetrics,
) -> Result<i64> {
    let side = thickness(strip, metrics)?;
    if horizontal {
        Ok(side)
    } else {
        strip.span(side)
    }
}

pub(super) fn widths(
    strip: &Swatches,
    horizontal: bool,
    theme: &TextRequestContext<'_, '_>,
    metrics: &LegendMetrics,
) -> Result<(ExactLength, ExactLength)> {
    let side = thickness(strip, metrics)?;
    let mut minimum = 0;
    let mut preferred = 0;
    let indices = crate::data::source::collect_source((0..strip.labels.len()).map(Ok))?;
    for (i, text) in strip.labels.iter().enumerate() {
        crate::operation::check()?;
        let appearance = text.appearance(theme.guide_text_appearance(GuideTextRole::Entry));
        if appearance.includes(i, &indices) {
            let (min, pref) = fit::authored_widths(theme, text, appearance, "swatch label")?;
            minimum = minimum.max(ceil_spatial_quanta(min)?);
            preferred = preferred.max(ceil_spatial_quanta(pref)?);
        }
    }
    let width = |label: i64| {
        if horizontal {
            let step = if strip.cell_size.is_none() && label > 0 {
                side.max(add(label, hard(&metrics.exact.column_gap)?)?)
            } else {
                side
            };
            length(strip.span(step)?)
        } else if label > 0 {
            length(add(add(side, hard(&metrics.exact.key_label_gap)?)?, label)?)
        } else {
            length(side)
        }
    };
    Ok((width(minimum)?, width(preferred.max(minimum))?))
}

#[derive(Debug)]
pub(crate) struct MeasuredSwatches {
    pub(super) width: ExactLength,
    pub(super) height: ExactLength,
    colors: Arc<[Color]>,
    horizontal: bool,
    step: i64,
    side: i64,
    labels: Vec<PlacedText>,
}

fn measure_labels(
    strip: &Swatches,
    horizontal: bool,
    limit: i64,
    indices: &[usize],
    theme: &TextRequestContext<'_, '_>,
    scope: &FitScope,
) -> std::result::Result<Vec<crate::layout::ResolvedTextPlan>, PlanError> {
    let mut request = *theme;
    if !horizontal {
        request.trial.height = strip
            .cell_size
            .map(crate::layout::kernel::LayoutScalar::quanta);
    }
    let mut plans = fit::collect(
        "swatch labels",
        strip.labels.iter().enumerate().map(|(i, text)| {
            crate::operation::check()?;
            let label = scope
                .child(AddressRole::LegendEntry, i)?
                .child(AddressRole::LegendLabel, 0)?;
            let alignment = if horizontal {
                TextAlignment::Center
            } else {
                TextAlignment::Start
            };
            fit::measured(crate::layout::text::request::measure_authored_occurrence(
                &request,
                text,
                text.appearance(theme.guide_text_appearance(GuideTextRole::Entry)),
                limit,
                text.resolved_alignment(alignment).into(),
                "swatch label",
                &label,
                (i, indices),
            ))
        }),
    )?;
    crate::layout::text::font_fit::uniform(theme, &mut plans, scope)?;
    Ok(plans)
}

pub(super) fn measure(
    strip: &Swatches,
    horizontal: bool,
    width: i64,
    theme: &TextRequestContext<'_, '_>,
    metrics: &LegendMetrics,
    scope: &FitScope,
) -> std::result::Result<MeasuredSwatches, PlanError> {
    let side = thickness(strip, metrics)?;
    let n =
        i64::try_from(strip.colors.len()).map_err(|_| Error::Data("too many swatches".into()))?;
    let mut step = if horizontal && strip.cell_size.is_none() {
        width / n
    } else {
        side
    };
    if width < if horizontal { strip.span(side)? } else { side } {
        return Err(scope
            .failure(FitKind::LegendOrGuide, "swatch cells exceed assigned width")
            .into());
    }
    let gap = if horizontal {
        hard(&metrics.exact.row_gap)?
    } else {
        hard(&metrics.exact.key_label_gap)?
    };
    let limit = if horizontal {
        step
    } else {
        (width - side).saturating_sub(gap).max(0)
    };
    let indices = crate::data::source::collect_source((0..strip.labels.len()).map(Ok))?;
    let mut plans = measure_labels(strip, horizontal, limit, &indices, theme, scope)?;
    let mut cross = 0;
    for plan in &mut plans {
        crate::operation::check()?;
        *plan = placement::reserve_rotation(plan.clone())?;
        if !plan.lines.is_empty() {
            let h = plan.occupied_height_quanta();
            if !horizontal && strip.cell_size.is_none() {
                step = step.max(add(h, hard(&metrics.exact.row_gap)?)?);
            }
            cross = cross.max(if horizontal {
                h
            } else {
                plan.occupied_width_quanta()
            });
        }
    }
    let along = strip.span(step)?;
    let across = if cross == 0 {
        side
    } else {
        add(add(side, gap)?, cross)?
    };
    let (w, h) = if horizontal {
        (along, across)
    } else {
        (across, along)
    };
    let mut edge = 0;
    let mut labels = fit::collect(
        "placed swatch labels",
        plans.into_iter().enumerate().map(|(index, plan)| {
            crate::operation::check()?;
            let start = pixels(edge);
            edge += step;
            let end = pixels(edge);
            let (cell, alignment) = if horizontal {
                (
                    PixelRect::new(start, end, -pixels(h), -pixels(h - cross)),
                    TextAlignment::Center,
                )
            } else {
                (
                    PixelRect::new(pixels(w - cross), pixels(w), -end, -start),
                    TextAlignment::Start,
                )
            };
            let (placement, _) = placement::place_block(&plan, cell, alignment, None)?;
            let label = scope
                .child(AddressRole::LegendEntry, index)?
                .child(AddressRole::LegendLabel, 0)?;
            let plan = placement::contain(plan, placement, cell, &label)?;
            Ok(PlacedText { plan, placement })
        }),
    )?;
    let region = PixelRect::new(0., pixels(w), -pixels(h), 0.);
    crate::layout::text::visibility::apply(&mut labels, &indices, region, !horizontal, scope)?;
    Ok(MeasuredSwatches {
        width: length(w)?,
        height: length(h)?,
        colors: strip.colors.clone(),
        horizontal,
        step,
        side,
        labels,
    })
}

impl MeasuredSwatches {
    pub(super) fn label_plans(&self) -> impl Iterator<Item = &crate::layout::ResolvedTextPlan> {
        self.labels.iter().map(|label| &label.plan)
    }

    pub(crate) fn observe_feedback(&self, round: &mut FeedbackRound) -> Result<()> {
        round.observe_count(usize::from(self.horizontal))?;
        round.observe_number(pixels(self.step))?;
        round.observe_number(pixels(self.side))?;
        for label in &self.labels {
            crate::operation::check()?;
            round.observe_text(&label.plan)?;
            round.observe_placement(label.placement)?;
        }
        Ok(())
    }

    pub(crate) fn visit_calls(
        &self,
        section: usize,
        x: f64,
        y: f64,
        emit: &mut impl FnMut(LegendCall) -> Result<()>,
    ) -> Result<()> {
        let side = pixels(self.side);
        let mut edge = 0;
        for (index, &color) in self.colors.iter().enumerate() {
            let start = pixels(edge);
            edge += self.step;
            let end = pixels(edge);
            let (left, right, bottom, top) = if self.horizontal {
                (x + start, x + end, y - side, y)
            } else {
                (x, x + side, y - end, y - start)
            };
            emit(LegendCall::Sample {
                section,
                index,
                style: FillStyle::tile(color),
                points: [
                    Point2D::new(left, bottom),
                    Point2D::new(right, bottom),
                    Point2D::new(right, top),
                    Point2D::new(left, top),
                ],
            })?;
        }
        for (index, label) in self.labels.iter().enumerate() {
            emit(LegendCall::text(
                section,
                GuideText::Label(GuideTextRole::Entry, index),
                label.shifted(x, y),
            ))?;
        }
        Ok(())
    }
}
