//! The independent cell/estimate/total common-text block outside scientific marks.

use super::slot::ExplanationPlan;
use crate::builder::PlotDescription;
use crate::layout::fit::{FitKind, FitScope, PlanError};
use crate::layout::interior::preference::panel;
use crate::orchestrator::registration::{PlotRegistration, PreparedFamily};
use crate::render::backend::PlacedText;
use crate::spec::PlotMeasureContext;
use crate::{plots::PlotKind, theme::TextTheme, Color, Error, Result, Text};

fn role<'a>(
    plot: &PlotDescription,
    theme: &'a crate::text::TextRequestContext<'_, '_>,
) -> Result<&'a TextTheme> {
    match plot.kind() {
        PlotKind::Heatmap | PlotKind::ConfusionMatrix | PlotKind::StageFunnel => {
            Ok(theme.text_contrast()?.select(Color::TRANSPARENT))
        }
        PlotKind::Waterfall => Ok(&theme.typography.annotations.waterfall_total),
        PlotKind::Indicator => Ok(&theme.typography.root.subtitle),
        _ => Ok(&theme.typography.annotations.estimate_detail),
    }
}

fn sources(
    plot: &PlotDescription,
    registered: Option<&PlotRegistration<'_>>,
    mut visit: impl FnMut(&Text) -> Result<()>,
) -> Result<()> {
    match plot.kind() {
        PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
            if let Some(marks) = family(registered, "Heatmap", |family| match family {
                PreparedFamily::Heatmap(marks) => Some(marks),
                _ => None,
            })? {
                if let Some(text) = marks.numeric_explanation() {
                    visit(text)?;
                }
            }
        }
        PlotKind::Coefficient => {
            if let Some(marks) = family(registered, "Coefficient", |family| match family {
                PreparedFamily::Estimate { marks, .. } => Some(marks),
                _ => None,
            })? {
                if let Some(text) = marks.numeric_explanation() {
                    visit(text)?;
                }
            }
        }
        PlotKind::Waterfall => {
            if let Some(marks) = family(registered, "Waterfall", |family| match family {
                PreparedFamily::Waterfall(marks) => Some(marks),
                _ => None,
            })? {
                for text in marks.total_explanations() {
                    visit(text)?;
                }
            }
        }
        PlotKind::StageFunnel => {
            if let Some(marks) = family(registered, "StageFunnel", |family| match family {
                PreparedFamily::StageFunnel(marks) => Some(marks),
                _ => None,
            })? {
                for text in marks.label_explanations() {
                    visit(text)?;
                }
            }
        }
        PlotKind::Indicator => {
            if let Some(marks) = family(registered, "Indicator", |family| match family {
                PreparedFamily::Indicator(marks) => Some(marks),
                _ => None,
            })? {
                for text in marks.numeric_explanations() {
                    visit(text)?;
                }
            }
        }
        _ => (),
    }
    Ok(())
}

fn family<'a, T>(
    registered: Option<&'a PlotRegistration<'_>>,
    owner: &str,
    select: impl Fn(&'a PreparedFamily) -> Option<&'a T>,
) -> Result<Option<&'a T>> {
    if registered.is_none_or(|registered| select(&registered.family).is_none()) {
        return Ok(None);
    }
    Ok(select(panel(registered, owner)?))
}

fn source<'a>(context: &PlotMeasureContext<'a, '_>) -> Result<Option<&'a Text>> {
    let plot = context.registered.source;
    match plot.kind() {
        PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
            Ok(
                family(Some(context.registered), "Heatmap", |family| match family {
                    PreparedFamily::Heatmap(marks) => Some(marks),
                    _ => None,
                })?
                .and_then(crate::plots::heatmap::HeatmapData::numeric_explanation),
            )
        }
        PlotKind::Coefficient => {
            Ok(family(
                Some(context.registered),
                "Coefficient",
                |family| match family {
                    PreparedFamily::Estimate { marks, .. } => Some(marks),
                    _ => None,
                },
            )?
            .and_then(crate::plots::interval_estimate::PreparedEstimate::numeric_explanation))
        }
        PlotKind::Waterfall => {
            if !matches!(&context.registered.family, PreparedFamily::Waterfall(_)) {
                return Ok(None);
            }
            context
                .registered
                .axes
                .coordinate()
                .ok_or_else(|| Error::Render("total explanation lacks prepared axes".into()))?;
            let x = context.axis_range(crate::layout::AxisSide::Bottom)?;
            let y = context.axis_range(crate::layout::AxisSide::Left)?;
            let PreparedFamily::Waterfall(marks) = panel(Some(context.registered), "Waterfall")?
            else {
                return Ok(None);
            };
            marks.total_explanation(&crate::layout::interior::tracks::projection(
                context.registered,
                x,
                y,
                context.assignment.local.body,
            )?)
        }
        PlotKind::StageFunnel => {
            Ok(family(
                Some(context.registered),
                "StageFunnel",
                |family| match family {
                    PreparedFamily::StageFunnel(marks) => Some(marks),
                    _ => None,
                },
            )?
            .and_then(|marks| marks.label_explanations().next()))
        }
        PlotKind::Indicator => {
            Ok(family(
                Some(context.registered),
                "Indicator",
                |family| match family {
                    PreparedFamily::Indicator(marks) => Some(marks),
                    _ => None,
                },
            )?
            .and_then(crate::plots::indicator::PreparedIndicator::primary_explanation))
        }
        _ => Ok(None),
    }
}

fn gap(theme: &crate::text::TextRequestContext<'_, '_>) -> Result<f64> {
    theme
        .panel_edge_lengths()?
        .top
        .pixels_rounded(crate::layout::kernel::SpatialRounding::Ceil)
}

pub(crate) fn preferred_width(
    plot: &PlotDescription,
    registered: Option<&PlotRegistration<'_>>,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<f64> {
    let mut width = 0.0_f64;
    sources(plot, registered, |text| {
        width = width.max(super::slot::preferred_width(
            text,
            role(plot, theme)?,
            theme,
        )?);
        Ok(())
    })?;
    Ok(width.max(axis_preferences(registered, operation, theme)?.0))
}

pub(crate) fn axis_preferences(
    registered: Option<&PlotRegistration<'_>>,
    operation: &crate::font::canonical::OperationContext,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64)> {
    let mut preferred = [0.0_f64; 2];
    // The axis owner later measures the actual selected set. Intrinsic probes
    // include common explanations without inventing scientific tick positions.
    if let Some((registered, axes)) = registered.and_then(|reg| Some((reg, reg.axes.coordinate()?)))
    {
        for (side, preferred) in preferred.iter_mut().enumerate() {
            let (effective, visible) = registered.effective_ticks(side);
            if !visible || effective.has_exact() || axes.categories(side).is_some() {
                continue;
            }
            let base = axes.axis(registered.source, side);
            if let Some(set) =
                base.numeric_probe(theme, registered.axis_numeric_binding(operation)?)?
            {
                if let Some(text) = set.explanation {
                    let preference = super::slot::preferred_width(
                        &text,
                        &theme.typography.axes.tick_label,
                        theme,
                    )?;
                    *preferred = preferred.max(preference);
                }
            }
        }
    }
    Ok((preferred[0], preferred[1]))
}

pub(crate) fn natural_height(
    plot: &PlotDescription,
    registered: Option<&PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    width: f64,
) -> Result<f64> {
    let mut height = 0.0_f64;
    sources(plot, registered, |text| {
        let plan = ExplanationPlan::measure(
            text,
            role(plot, theme)?,
            width,
            crate::text::TextAlignment::Start,
            theme,
            &FitScope::root(),
        )
        .map_err(PlanError::into_error)?;
        if let Some(plan) = plan {
            height = height.max(plan.height + gap(theme)?);
        }
        Ok(())
    })?;
    Ok(height)
}

/// One optional operand, kept inline in the selected annotation plan.
#[derive(Debug)]
pub(crate) enum ValueExplanation {
    Placed(PlacedText),
    Hidden(f64),
}

pub(crate) fn reserve(
    factory: &crate::orchestrator::assignment::PlotMeasureAssignmentFactory<'_, '_>,
    assignment: crate::orchestrator::assignment::PlotMeasureAssignment,
    guides: crate::decorations::legend::discrete::scoped::GuideConsumption<'_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    fit_scope: &FitScope,
) -> std::result::Result<
    (
        crate::orchestrator::assignment::PlotMeasureAssignment,
        Option<ValueExplanation>,
    ),
    PlanError,
> {
    let (body, text) = {
        let context = factory.context(&assignment, guides, fit_scope)?;
        let Some(text) = source(&context)? else {
            return Ok((assignment, None));
        };
        let style = role(context.registered.source, request)?;
        let plan = ExplanationPlan::measure(
            text,
            style,
            assignment.body.width(),
            crate::text::TextAlignment::Start,
            request,
            fit_scope,
        )?;
        let Some(plan) = plan else {
            let size = text.appearance(style).theme.get_font_size();
            return Ok((assignment, Some(ValueExplanation::Hidden(size))));
        };
        let mut body = assignment.body;
        body.y1 -= plan.height + gap(request)?;
        if body.height() <= 0.0 {
            return Err(fit_scope
                .failure(
                    FitKind::Text,
                    "required numeric explanation leaves no mark body",
                )
                .into());
        }
        (body, plan.at(assignment.body.x0, assignment.body.y1))
    };
    Ok((
        factory.apply_change(
            assignment,
            crate::orchestrator::assignment::PlotAssignmentChange::NumericExplanation { body },
        )?,
        Some(ValueExplanation::Placed(text)),
    ))
}
